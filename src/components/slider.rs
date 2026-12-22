//! Gauges the user can drag, in widgets and cards alike.

use crate::config::WidgetKind;
use crate::model::{Control, MediaCommand, VolumeChange};
use crate::render::Rect;

/// Gauges are thin: they can be grabbed from this far around, in DIPs.
const REACH: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Volume,
    /// The position in the track.
    Track,
}

impl SliderKind {
    /// `None` for the readings that can only be looked at.
    pub fn of(kind: WidgetKind) -> Option<Self> {
        match kind {
            WidgetKind::Volume => Some(Self::Volume),
            WidgetKind::Media => Some(Self::Track),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slider {
    pub kind: SliderKind,
    pub track: Rect,
    /// Fills upwards.
    pub vertical: bool,
    /// The percentage that fills it.
    pub max: f32,
}

impl Slider {
    pub fn near(&self, x: f32, y: f32) -> bool {
        self.track.inflate(REACH).contains(x, y)
    }

    fn share(&self, x: f32, y: f32) -> f32 {
        let track = self.track;
        let share = if self.vertical {
            (track.y + track.height - y) / track.height.max(1.0)
        } else {
            (x - track.x) / track.width.max(1.0)
        };
        share.clamp(0.0, 1.0)
    }

    fn control(&self, share: f32) -> Control {
        let percent = (share * self.max).min(100.0);
        match self.kind {
            SliderKind::Volume => Control::Volume(VolumeChange::Set(percent.round() as u8)),
            SliderKind::Track => {
                Control::Media(MediaCommand::SeekTo((percent * 10.0).round() as u16))
            }
        }
    }
}

/// A gauge held by the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub slider: Slider,
    /// How full it is shown, from 0 to 1: the reading only follows later.
    pub share: f32,
}

impl Drag {
    pub fn start(slider: Slider, x: f32, y: f32) -> (Self, Option<Control>) {
        let share = slider.share(x, y);
        let drag = Self { slider, share };
        (drag, drag.live())
    }

    /// Follows the pointer. Returns what to change right away, if anything.
    pub fn follow(&mut self, x: f32, y: f32) -> Option<Control> {
        let before = self.live();
        self.share = self.slider.share(x, y);
        self.live().filter(|control| Some(*control) != before)
    }

    /// What to change once released.
    pub fn end(self) -> Option<Control> {
        match self.slider.kind {
            SliderKind::Volume => None,
            SliderKind::Track => Some(self.slider.control(self.share)),
        }
    }

    /// The volume is heard while it changes. Players take a while to seek: only where the
    /// gauge is dropped counts.
    fn live(&self) -> Option<Control> {
        match self.slider.kind {
            SliderKind::Volume => Some(self.slider.control(self.share)),
            SliderKind::Track => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(kind: SliderKind) -> Slider {
        Slider {
            kind,
            track: Rect {
                x: 10.0,
                y: 20.0,
                width: 200.0,
                height: 4.0,
            },
            vertical: false,
            max: 100.0,
        }
    }

    fn volume(level: u8) -> Option<Control> {
        Some(Control::Volume(VolumeChange::Set(level)))
    }

    #[test]
    fn the_volume_follows_the_pointer() {
        let (mut drag, first) = Drag::start(slider(SliderKind::Volume), 60.0, 22.0);
        assert_eq!(first, volume(25));
        assert_eq!(drag.follow(110.0, 90.0), volume(50));
        // Less than a percent further: nothing to change.
        assert_eq!(drag.follow(110.5, 90.0), None);
        assert_eq!(drag.follow(900.0, 22.0), volume(100));
        assert_eq!(drag.follow(0.0, 22.0), volume(0));
        assert_eq!(drag.end(), None);
    }

    #[test]
    fn a_track_seeks_once_dropped() {
        let (mut drag, first) = Drag::start(slider(SliderKind::Track), 60.0, 22.0);
        assert_eq!(first, None);
        assert_eq!(drag.follow(35.0, 22.0), None);
        let seek = Control::Media(MediaCommand::SeekTo(125));
        assert_eq!(drag.end(), Some(seek));
    }

    #[test]
    fn a_vertical_gauge_fills_upwards_to_its_max() {
        let slider = Slider {
            track: Rect {
                x: 0.0,
                y: 0.0,
                width: 6.0,
                height: 100.0,
            },
            vertical: true,
            max: 50.0,
            ..slider(SliderKind::Volume)
        };
        assert_eq!(Drag::start(slider, 3.0, 20.0).1, volume(40));
    }

    #[test]
    fn a_thin_gauge_is_grabbed_from_around() {
        let slider = slider(SliderKind::Volume);
        assert!(slider.near(5.0, 28.0));
        assert!(!slider.near(50.0, 31.0));
    }
}
