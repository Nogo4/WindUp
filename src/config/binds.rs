//! `[[binds]]`: a shortcut and what it does.
//!
//! ```toml
//! [[binds]]
//! keys = "Win+Alt+Left"
//! action = "place"
//! x = "0%"
//! y = "0%"
//! width = "50%"
//! height = "100%"
//!
//! [[binds]]
//! keys = "Win+Alt+C"
//! actions = [
//!   { action = "resize", to = ["60%", "70%"] },
//!   { action = "move", to = ["20%", "15%"] },
//! ]
//! ```

use serde::Deserialize;
use serde::de::{self, Deserializer};

use crate::model::{Amount, Placement, Shortcut, Target};

#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    pub keys: Shortcut,
    /// Run in order. Never empty.
    pub actions: Vec<BindAction>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BindAction {
    /// Moves or resizes the focused window.
    Place(Placement),
    /// Shows a workspace (a special one toggles).
    Workspace(Target),
    /// Sends the focused window to a workspace, the view following it or not.
    MoveToWorkspace { target: Target, follow: bool },
    /// Opens or closes a special workspace on the focused monitor (`""` = the unnamed one).
    ToggleSpecial(String),
    /// Puts every bar away, or brings them back and keeps them out.
    ToggleBar,
}

impl<'de> Deserialize<'de> for Bind {
    /// By hand: one action can sit in the bind's own table, next to `keys`, which serde's
    /// `flatten` cannot combine with refusing unknown keys.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut table = toml::Table::deserialize(d)?;
        let keys = match table.remove("keys") {
            Some(toml::Value::String(text)) => text.parse().map_err(de::Error::custom)?,
            Some(other) => {
                return Err(de::Error::custom(format!(
                    "`keys` must be a shortcut like \"Win+Alt+Left\", not {other}"
                )));
            }
            None => return Err(de::Error::missing_field("keys")),
        };
        let actions = match table.remove("actions") {
            None => vec![action(table)],
            Some(_) if !table.is_empty() => {
                return Err(de::Error::custom(
                    "a bind has either `action` and its keys, or `actions`, not both",
                ));
            }
            Some(toml::Value::Array(list)) if !list.is_empty() => list
                .into_iter()
                .map(|item| match item {
                    toml::Value::Table(table) => action(table),
                    other => Err(format!("an action must be a table, not {other}")),
                })
                .collect(),
            Some(_) => {
                return Err(de::Error::custom(
                    "`actions` must be a non-empty list of { action = \"…\", … }",
                ));
            }
        };
        let actions = actions
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(|e| de::Error::custom(format!("bind `{keys}`: {e}")))?;
        Ok(Bind { keys, actions })
    }
}

fn action(table: toml::Table) -> Result<BindAction, String> {
    let raw: RawAction = toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| e.message().to_owned())?;
    raw.into_action()
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
enum RawAction {
    Move {
        to: Option<[RawAmount; 2]>,
        by: Option<[RawAmount; 2]>,
    },
    Resize {
        to: Option<[RawAmount; 2]>,
        by: Option<[RawAmount; 2]>,
    },
    Place {
        x: RawAmount,
        y: RawAmount,
        width: RawAmount,
        height: RawAmount,
    },
    Workspace {
        workspace: RawTarget,
    },
    MoveToWorkspace {
        workspace: RawTarget,
    },
    MoveToWorkspaceSilent {
        workspace: RawTarget,
    },
    ToggleSpecial {
        name: Option<String>,
    },
    ToggleBar {},
}

impl RawAction {
    fn into_action(self) -> Result<BindAction, String> {
        let placement = match self {
            RawAction::Workspace { workspace } => {
                return Ok(BindAction::Workspace(workspace.target()?));
            }
            RawAction::MoveToWorkspace { workspace } => {
                return Ok(BindAction::MoveToWorkspace {
                    target: workspace.target()?,
                    follow: true,
                });
            }
            RawAction::MoveToWorkspaceSilent { workspace } => {
                return Ok(BindAction::MoveToWorkspace {
                    target: workspace.target()?,
                    follow: false,
                });
            }
            RawAction::ToggleSpecial { name } => {
                return Ok(BindAction::ToggleSpecial(name.unwrap_or_default()));
            }
            RawAction::ToggleBar {} => return Ok(BindAction::ToggleBar),
            RawAction::Move { to, by } => match (to, by) {
                (Some([x, y]), None) => Placement::MoveTo {
                    x: x.amount()?,
                    y: y.amount()?,
                },
                (None, Some([dx, dy])) => Placement::MoveBy {
                    dx: dx.amount()?,
                    dy: dy.amount()?,
                },
                _ => return Err("`move` needs either `to` or `by`".into()),
            },
            RawAction::Resize { to, by } => match (to, by) {
                (Some([width, height]), None) => Placement::ResizeTo {
                    width: width.positive_amount()?,
                    height: height.positive_amount()?,
                },
                (None, Some([dw, dh])) => Placement::ResizeBy {
                    dw: dw.amount()?,
                    dh: dh.amount()?,
                },
                _ => return Err("`resize` needs either `to` or `by`".into()),
            },
            RawAction::Place {
                x,
                y,
                width,
                height,
            } => Placement::Place {
                x: x.amount()?,
                y: y.amount()?,
                width: width.positive_amount()?,
                height: height.positive_amount()?,
            },
        };
        Ok(BindAction::Place(placement))
    }
}

/// `3`, `"+1"`, `"-1"`, `"previous"`, `"special"` or `"special:<name>"`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawTarget {
    Number(i64),
    Text(String),
}

impl RawTarget {
    fn target(self) -> Result<Target, String> {
        let text = match self {
            RawTarget::Number(n) if n >= 1 => return Ok(Target::Number(n as u32)),
            RawTarget::Number(n) => return Err(format!("workspaces are numbered from 1, not {n}")),
            RawTarget::Text(text) => text,
        };
        let step =
            |sign: i32, rest: &str| rest.parse::<i32>().ok().map(|n| Target::Relative(sign * n));
        let target = match text.as_str() {
            "previous" => Some(Target::Previous),
            "special" => Some(Target::Special(String::new())),
            _ if text.starts_with("special:") => {
                Some(Target::Special(text["special:".len()..].into()))
            }
            _ if text.starts_with('+') => step(1, &text[1..]),
            _ if text.starts_with('-') => step(-1, &text[1..]),
            _ => text.parse().ok().filter(|&n| n >= 1).map(Target::Number),
        };
        target.ok_or_else(|| {
            format!(
                "`{text}` is not a workspace: use a number, \"+1\", \"-1\", \"previous\" or \"special:<name>\""
            )
        })
    }
}

/// A number of pixels, or a `"N%"` string.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawAmount {
    Number(f32),
    Text(String),
}

impl RawAmount {
    fn amount(self) -> Result<Amount, String> {
        match self {
            RawAmount::Number(value) => Ok(Amount::Pixels(value)),
            RawAmount::Text(text) => text
                .strip_suffix('%')
                .and_then(|number| number.trim().parse().ok())
                .map(Amount::Percent)
                .ok_or_else(|| format!("`{text}` is not an amount: use pixels (40) or \"N%\"")),
        }
    }

    fn positive_amount(self) -> Result<Amount, String> {
        match self.amount()? {
            Amount::Pixels(value) | Amount::Percent(value) if value <= 0.0 => {
                Err(format!("a size must be greater than 0, not {value}"))
            }
            amount => Ok(amount),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::load::parse;

    use super::*;
    use Amount::{Percent, Pixels};

    fn binds(text: &str) -> Vec<Bind> {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.binds
    }

    #[test]
    fn one_action_sits_next_to_the_keys() {
        let all = binds(
            "[[binds]]\nkeys = \"Win+Alt+Left\"\naction = \"place\"\n\
             x = \"0%\"\ny = 0\nwidth = \"50%\"\nheight = \"100 %\"\n\
             [[binds]]\nkeys = \"Win+Alt+L\"\naction = \"move\"\nby = [40, -2.5]\n",
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].keys.to_string(), "Alt+Win+Left");
        assert_eq!(
            all[0].actions,
            [BindAction::Place(Placement::Place {
                x: Percent(0.0),
                y: Pixels(0.0),
                width: Percent(50.0),
                height: Percent(100.0),
            })]
        );
        assert_eq!(
            all[1].actions,
            [BindAction::Place(Placement::MoveBy {
                dx: Pixels(40.0),
                dy: Pixels(-2.5),
            })]
        );
    }

    #[test]
    fn several_actions_run_in_order() {
        let all = binds(
            "[[binds]]\nkeys = \"Win+Alt+C\"\nactions = [\n\
             { action = \"resize\", to = [\"60%\", \"70%\"] },\n\
             { action = \"move\", to = [\"20%\", \"15%\"] },\n]\n",
        );
        assert_eq!(
            all[0].actions,
            [
                BindAction::Place(Placement::ResizeTo {
                    width: Percent(60.0),
                    height: Percent(70.0),
                }),
                BindAction::Place(Placement::MoveTo {
                    x: Percent(20.0),
                    y: Percent(15.0),
                }),
            ]
        );
    }

    #[test]
    fn mistakes_are_reported_with_their_line() {
        for (text, expected) in [
            (
                "action = \"move\"\nto = [0, 0]\nby = [1, 1]",
                "either `to` or `by`",
            ),
            ("action = \"move\"\nby = [\"40px\", 0]", "40px"),
            ("action = \"fly\"", "fly"),
            ("action = \"move\"\nby = [1, 1]\nspeed = 3", "speed"),
            ("action = \"resize\"\nto = [0, \"50%\"]", "greater than 0"),
            (
                "action = \"move\"\nactions = [{ action = \"move\", by = [1, 1] }]",
                "not both",
            ),
            ("actions = []", "non-empty"),
        ] {
            let loaded = parse(&format!("[[binds]]\nkeys = \"Win+M\"\n{text}\n"));
            assert_eq!(loaded.errors.len(), 1, "{text}");
            let error = &loaded.errors[0];
            assert!(error.contains(expected), "{text}: {error}");
            assert!(error.contains("line "), "{text}: {error}");
        }
        let loaded = parse("[[binds]]\nkeys = \"M\"\naction = \"move\"\nby = [1, 1]\n");
        assert!(
            loaded.errors[0].contains("at least one"),
            "{}",
            loaded.errors[0]
        );
    }

    #[test]
    fn workspace_actions() {
        let all = binds(
            "[[binds]]\nkeys = \"Win+1\"\naction = \"workspace\"\nworkspace = 1\n\
             [[binds]]\nkeys = \"Win+Shift+2\"\naction = \"move-to-workspace-silent\"\nworkspace = \"+1\"\n\
             [[binds]]\nkeys = \"Win+S\"\naction = \"toggle-special\"\n\
             [[binds]]\nkeys = \"Win+Shift+S\"\naction = \"move-to-workspace\"\nworkspace = \"special:term\"\n\
             [[binds]]\nkeys = \"Win+Tab\"\naction = \"workspace\"\nworkspace = \"previous\"\n\
             [[binds]]\nkeys = \"Win+B\"\naction = \"toggle-bar\"\n",
        );
        let actions: Vec<_> = all.into_iter().map(|b| b.actions[0].clone()).collect();
        assert_eq!(
            actions,
            [
                BindAction::Workspace(Target::Number(1)),
                BindAction::MoveToWorkspace {
                    target: Target::Relative(1),
                    follow: false
                },
                BindAction::ToggleSpecial(String::new()),
                BindAction::MoveToWorkspace {
                    target: Target::Special("term".into()),
                    follow: true
                },
                BindAction::Workspace(Target::Previous),
                BindAction::ToggleBar,
            ]
        );
        for bad in ["0", "\"zero\"", "\"+x\""] {
            let loaded = parse(&format!(
                "[[binds]]\nkeys = \"Win+1\"\naction = \"workspace\"\nworkspace = {bad}\n"
            ));
            assert_eq!(loaded.errors.len(), 1, "{bad}");
        }
    }

    #[test]
    fn a_bad_bind_does_not_drop_the_others() {
        let loaded = parse(
            "[[binds]]\nkeys = \"Win+A\"\naction = \"fly\"\n\
             [[binds]]\nkeys = \"Win+B\"\naction = \"move\"\nby = [1, 1]\n",
        );
        assert_eq!(loaded.errors.len(), 1);
        let kept: Vec<_> = loaded
            .config
            .binds
            .iter()
            .map(|b| b.keys.to_string())
            .collect();
        assert_eq!(kept, ["Win+B"]);
    }
}
