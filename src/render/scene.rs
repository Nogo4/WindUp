use super::types::{Color, Rect, TextStyle};

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    RoundedRect {
        rect: Rect,
        radius: f32,
        color: Color,
    },
    Text {
        text: String,
        rect: Rect,
        style: TextStyle,
        color: Color,
    },
}

/// What a component wants on its layer, in layer-local DIPs. Comparing two scenes tells whether
/// a redraw is needed at all.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    commands: Vec<DrawCommand>,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rounded_rect(mut self, rect: Rect, radius: f32, color: Color) -> Self {
        self.commands.push(DrawCommand::RoundedRect {
            rect,
            radius,
            color,
        });
        self
    }

    pub fn text(
        mut self,
        text: impl Into<String>,
        rect: Rect,
        style: TextStyle,
        color: Color,
    ) -> Self {
        self.commands.push(DrawCommand::Text {
            text: text.into(),
            rect,
            style,
            color,
        });
        self
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }
}
