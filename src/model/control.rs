//! What the user can change from a component: the sound volume and the media player.

use super::{Topic, Volume};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Volume(VolumeChange),
    Media(MediaCommand),
}

impl Control {
    /// The source that carries it out runs only when something subscribes to this topic.
    pub fn topic(self) -> Topic {
        match self {
            Self::Volume(_) => Topic::Audio,
            Self::Media(_) => Topic::Media,
        }
    }
}

/// For the default output device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeChange {
    /// Percent.
    Set(u8),
    By(i8),
    ToggleMute,
}

impl VolumeChange {
    pub fn apply(self, volume: Volume) -> Volume {
        match self {
            // As the volume slider and keys of Windows do: turning the sound up brings it back.
            Self::Set(level) => Volume {
                level: level.min(100),
                muted: volume.muted && level == 0,
            },
            Self::By(by) => Volume {
                level: volume.level.saturating_add_signed(by).min(100),
                muted: volume.muted && by <= 0,
            },
            Self::ToggleMute => Volume {
                muted: !volume.muted,
                ..volume
            },
        }
    }
}

/// For the player Windows shows first in its media panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    Stop,
    /// Seconds.
    SeekBy(i32),
    /// Thousandths of the track.
    SeekTo(u16),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_stays_within_its_range() {
        let at = |level| Volume {
            level,
            muted: false,
        };
        assert_eq!(VolumeChange::By(5).apply(at(43)), at(48));
        assert_eq!(VolumeChange::By(5).apply(at(98)), at(100));
        assert_eq!(VolumeChange::By(-5).apply(at(3)), at(0));
        assert_eq!(VolumeChange::Set(30).apply(at(80)), at(30));
    }

    #[test]
    fn turning_the_sound_up_unmutes() {
        let muted = Volume {
            level: 40,
            muted: true,
        };
        assert!(!VolumeChange::By(5).apply(muted).muted);
        assert!(!VolumeChange::Set(20).apply(muted).muted);
        assert!(VolumeChange::By(-5).apply(muted).muted);
        assert_eq!(
            VolumeChange::ToggleMute.apply(muted),
            Volume {
                level: 40,
                muted: false
            }
        );
    }
}
