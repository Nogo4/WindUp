//! `[workspaces]`: Hyprland-style workspaces exist only when this section is present.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::validate::easing;
use crate::render::Easing;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspacesConfig {
    /// `workspace N` on the workspace already shown goes back to the previous one.
    pub back_and_forth: bool,
    /// Move the cursor to the monitor that gets the focus.
    pub warp_cursor: bool,
    pub rule: Vec<WorkspaceRule>,
    pub animation: SwitchAnimation,
}

/// `[workspaces.animation]`: how a monitor goes from one workspace to another.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SwitchAnimation {
    pub style: SwitchStyle,
    /// How a special workspace opens over the regular one and closes again. `slide-vertical`
    /// (the default, as in Hyprland) brings it down from the top and takes it back up.
    pub special: SwitchStyle,
    /// Milliseconds; 0 switches at once.
    pub duration: u64,
    #[serde(deserialize_with = "easing")]
    pub easing: Easing,
}

impl Default for SwitchAnimation {
    fn default() -> Self {
        Self {
            style: SwitchStyle::Slide,
            special: SwitchStyle::SlideVertical,
            duration: 250,
            easing: Easing::EaseOutCubic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchStyle {
    /// Sideways: a higher workspace comes from the right.
    Slide,
    /// Up and down: a higher workspace comes from below.
    SlideVertical,
    Fade,
    None,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceRule {
    #[serde(deserialize_with = "workspace_number")]
    pub workspace: u32,
    #[serde(default)]
    pub monitor: Option<MonitorRef>,
    #[serde(default)]
    pub persistent: bool,
}

/// A monitor in the config.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum MonitorRef {
    /// 1 is the leftmost monitor; counted again whenever monitors change.
    Index(u32),
    /// The device name, `\\.\DISPLAY2`.
    Name(String),
}

pub fn workspace_number<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let value = u32::deserialize(d)?;
    if value >= 1 {
        Ok(value)
    } else {
        Err(de::Error::custom("workspaces are numbered from 1"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    #[test]
    fn reads_options_and_rules() {
        let loaded = parse(
            "[workspaces]\nback_and_forth = true\n\
             [[workspaces.rule]]\nworkspace = 3\nmonitor = 2\npersistent = true\n\
             [[workspaces.rule]]\nworkspace = 4\nmonitor = '\\\\.\\DISPLAY1'\n",
        );
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let config = loaded.config.workspaces.unwrap();
        assert!(config.back_and_forth && !config.warp_cursor);
        assert_eq!(
            config.rule,
            [
                WorkspaceRule {
                    workspace: 3,
                    monitor: Some(MonitorRef::Index(2)),
                    persistent: true,
                },
                WorkspaceRule {
                    workspace: 4,
                    monitor: Some(MonitorRef::Name(r"\\.\DISPLAY1".into())),
                    persistent: false,
                },
            ]
        );
    }

    #[test]
    fn the_switch_slides_unless_told_otherwise() {
        let loaded = parse("[workspaces]\n");
        let animation = loaded.config.workspaces.unwrap().animation;
        assert_eq!(animation.style, SwitchStyle::Slide);
        assert_eq!(animation.special, SwitchStyle::SlideVertical);
        let loaded = parse(
            "[workspaces.animation]\nstyle = \"slide-vertical\"\nspecial = \"fade\"\nduration = 300\neasing = \"linear\"\n",
        );
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let animation = loaded.config.workspaces.unwrap().animation;
        assert_eq!(
            (
                animation.style,
                animation.special,
                animation.duration,
                animation.easing
            ),
            (
                SwitchStyle::SlideVertical,
                SwitchStyle::Fade,
                300,
                Easing::Linear
            )
        );
    }

    #[test]
    fn workspace_zero_does_not_exist() {
        let loaded = parse("[workspaces]\n[[workspaces.rule]]\nworkspace = 0\n");
        assert!(loaded.errors[0].contains("from 1"), "{}", loaded.errors[0]);
    }
}
