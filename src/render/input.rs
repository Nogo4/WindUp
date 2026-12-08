use crate::model::MouseButton;

/// What the pointer did over an interactive layer, at a layer-local position in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerInput {
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Move,
    /// The pointer left the layer: the position is meaningless.
    Leave,
    Press(MouseButton),
    Release(MouseButton),
}

impl super::Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}
