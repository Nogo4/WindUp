use std::time::Duration;

use crate::model::MouseButton;

/// Input received by an interactive layer: the pointer at a layer-local position in DIPs, and
/// a few things that have no position (a timer the layer asked for, keys while it has the
/// focus).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LayerInput {
    pub kind: InputKind,
    /// Meaningless for the kinds that have no position.
    pub x: f32,
    pub y: f32,
    /// Held down when a mouse button was pressed or released.
    pub shift: bool,
    pub ctrl: bool,
}

impl LayerInput {
    #[cfg(test)]
    pub fn at(kind: InputKind, x: f32, y: f32) -> Self {
        Self {
            kind,
            x,
            y,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Move,
    /// The pointer left the layer: the position is meaningless.
    Leave,
    Press(MouseButton),
    Release(MouseButton),
    /// One notch of the wheel.
    Scroll(Wheel),
    /// The delay asked for with `Backend::set_timer` is over.
    Timer,
    /// The screen shows a new frame: time for the next step of an animation. Carries the
    /// time since the previous frame.
    Frame(Duration),
    /// Only popups, which take the focus, get keys.
    Key(NavKey),
    /// Text typed in a popup, as the keyboard layout makes it.
    Char(char),
    /// A popup lost the focus: the user clicked elsewhere.
    Deactivated,
}

impl InputKind {
    /// Whether the input has a position.
    pub fn is_pointer(self) -> bool {
        matches!(
            self,
            Self::Move | Self::Leave | Self::Press(_) | Self::Release(_) | Self::Scroll(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wheel {
    /// Away from the user.
    Up,
    Down,
}

/// The keys a popup reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Enter,
    /// Comes as an `InputKind::Char` too.
    Space,
    Escape,
    Backspace,
    /// Ctrl+Backspace.
    DeleteWord,
}

impl super::Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    /// Grown by `by` on every side.
    pub fn inflate(&self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    pub fn offset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..*self
        }
    }
}
