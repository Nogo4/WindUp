//! What `on_click`, `on_scroll_up`... do: open something, or control the sound or the player.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use crate::model::{Control, MediaCommand, VolumeChange};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickAction {
    /// A program, file or link (`taskmgr`, `ms-settings:about`...).
    Launch(String),
    /// `volume:...` or `media:...`.
    Control(Control),
}

impl<'de> Deserialize<'de> for ClickAction {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let control = match text.split_once(':') {
            Some(("volume", change)) => volume(change).map(Control::Volume).ok_or(
                "expected `volume:mute`, `volume:+5`, `volume:-5` or `volume:50` (0 to 100)",
            ),
            Some(("media", command)) => media(command).map(Control::Media).ok_or(
                "expected `media:play-pause`, `media:next`, `media:previous`, `media:stop`, or \
                 seconds like `media:+10` and `media:-10`",
            ),
            _ => return Ok(Self::Launch(text)),
        };
        control
            .map(Self::Control)
            .map_err(|expected| de::Error::custom(format!("`{text}`: {expected}")))
    }
}

fn volume(change: &str) -> Option<VolumeChange> {
    if change == "mute" {
        return Some(VolumeChange::ToggleMute);
    }
    let number: i16 = change.parse().ok()?;
    if !(-100..=100).contains(&number) {
        return None;
    }
    // The sign tells a step from a level.
    if change.starts_with(['+', '-']) {
        (number != 0).then_some(VolumeChange::By(number as i8))
    } else {
        Some(VolumeChange::Set(number as u8))
    }
}

fn media(command: &str) -> Option<MediaCommand> {
    Some(match command {
        "play-pause" => MediaCommand::PlayPause,
        "next" => MediaCommand::Next,
        "previous" => MediaCommand::Previous,
        "stop" => MediaCommand::Stop,
        seconds if seconds.starts_with(['+', '-']) => {
            MediaCommand::SeekBy(seconds.parse().ok().filter(|s| *s != 0)?)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn action(text: &str) -> Option<ClickAction> {
        let loaded = parse(&format!("[[widgets]]\non_click = \"{text}\""));
        loaded.config.widgets.into_iter().next()?.on_click
    }

    #[test]
    fn reads_controls() {
        let volume = |change| Some(ClickAction::Control(Control::Volume(change)));
        assert_eq!(action("volume:mute"), volume(VolumeChange::ToggleMute));
        assert_eq!(action("volume:+5"), volume(VolumeChange::By(5)));
        assert_eq!(action("volume:-100"), volume(VolumeChange::By(-100)));
        assert_eq!(action("volume:0"), volume(VolumeChange::Set(0)));
        let media = |command| Some(ClickAction::Control(Control::Media(command)));
        assert_eq!(action("media:play-pause"), media(MediaCommand::PlayPause));
        assert_eq!(action("media:-10"), media(MediaCommand::SeekBy(-10)));
    }

    #[test]
    fn anything_else_is_opened() {
        for target in ["taskmgr", "ms-settings:sound", "https://example.com"] {
            assert_eq!(action(target), Some(ClickAction::Launch(target.into())));
        }
    }

    #[test]
    fn mistakes_are_rejected() {
        for text in [
            "volume:",
            "volume:loud",
            "volume:101",
            "volume:+0",
            "volume:-101",
            "media:play",
            "media:10",
        ] {
            assert_eq!(action(text), None, "{text}");
        }
    }
}
