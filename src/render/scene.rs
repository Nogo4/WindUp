use super::{Color, Rect, TextStyle};
use crate::model::ImageId;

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
    /// The border of a rounded rectangle, drawn inside `rect`.
    RoundedRectOutline {
        rect: Rect,
        radius: f32,
        color: Color,
        width: f32,
    },
    /// A picture from the image store, stretched to `rect`.
    Image { id: ImageId, rect: Rect },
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

    pub fn rounded_rect_outline(
        mut self,
        rect: Rect,
        radius: f32,
        color: Color,
        width: f32,
    ) -> Self {
        self.commands.push(DrawCommand::RoundedRectOutline {
            rect,
            radius,
            color,
            width,
        });
        self
    }

    pub fn image(mut self, id: ImageId, rect: Rect) -> Self {
        self.commands.push(DrawCommand::Image { id, rect });
        self
    }

    pub fn command(mut self, command: DrawCommand) -> Self {
        self.commands.push(command);
        self
    }

    pub fn into_commands(self) -> Vec<DrawCommand> {
        self.commands
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }
}
