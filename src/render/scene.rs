use super::{Corners, Paint, Rect, Shadow, TextStyle};
use crate::model::ImageId;

/// How a picture fills a box of another shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Stretched to the box.
    #[default]
    Stretch,
    /// Fills the box, what sticks out being cut.
    Cover,
    /// Whole, with room left on two sides.
    Contain,
}

/// The look of a box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub background: Option<Paint>,
    pub border: Option<Paint>,
    pub border_width: f32,
    pub corners: Corners,
    pub shadow: Option<Shadow>,
}

impl Frame {
    /// How far its shadow reaches around it.
    pub fn reach(&self) -> [f32; 4] {
        self.shadow.map_or([0.0; 4], |shadow| shadow.reach())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    RoundedRect {
        rect: Rect,
        corners: Corners,
        paint: Paint,
    },
    Text {
        text: String,
        rect: Rect,
        style: TextStyle,
        paint: Paint,
    },
    /// The border of a rounded rectangle, drawn inside `rect`.
    RoundedRectOutline {
        rect: Rect,
        corners: Corners,
        paint: Paint,
        width: f32,
    },
    /// The shadow of a rounded rectangle, drawn only outside of it.
    Shadow {
        rect: Rect,
        corners: Corners,
        shadow: Shadow,
    },
    /// Part of a circle, drawn inside `rect`. Angles are in degrees, clockwise from the top.
    Arc {
        rect: Rect,
        start: f32,
        sweep: f32,
        width: f32,
        paint: Paint,
    },
    /// A picture from the image store.
    Image {
        id: ImageId,
        rect: Rect,
        corners: Corners,
        fit: Fit,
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

    pub fn rounded_rect(
        self,
        rect: Rect,
        corners: impl Into<Corners>,
        paint: impl Into<Paint>,
    ) -> Self {
        self.command(DrawCommand::RoundedRect {
            rect,
            corners: corners.into(),
            paint: paint.into(),
        })
    }

    pub fn text(
        self,
        text: impl Into<String>,
        rect: Rect,
        style: TextStyle,
        paint: impl Into<Paint>,
    ) -> Self {
        self.command(DrawCommand::Text {
            text: text.into(),
            rect,
            style,
            paint: paint.into(),
        })
    }

    pub fn rounded_rect_outline(
        self,
        rect: Rect,
        corners: impl Into<Corners>,
        paint: impl Into<Paint>,
        width: f32,
    ) -> Self {
        self.command(DrawCommand::RoundedRectOutline {
            rect,
            corners: corners.into(),
            paint: paint.into(),
            width,
        })
    }

    /// A box as the config describes it: its shadow, its background, then its border.
    pub fn framed(self, rect: Rect, frame: &Frame) -> Self {
        let mut scene = self.shadow(rect, frame.corners, frame.shadow);
        if let Some(background) = frame.background {
            scene = scene.rounded_rect(rect, frame.corners, background);
        }
        match frame.border {
            Some(border) if frame.border_width > 0.0 => {
                scene.rounded_rect_outline(rect, frame.corners, border, frame.border_width)
            }
            _ => scene,
        }
    }

    /// Nothing without a shadow, so that callers can pass on what the config says.
    pub fn shadow(self, rect: Rect, corners: Corners, shadow: Option<Shadow>) -> Self {
        match shadow {
            Some(shadow) => self.command(DrawCommand::Shadow {
                rect,
                corners,
                shadow,
            }),
            None => self,
        }
    }

    /// Stretched to `rect`.
    pub fn image(self, id: ImageId, rect: Rect) -> Self {
        self.command(DrawCommand::Image {
            id,
            rect,
            corners: Corners::default(),
            fit: Fit::Stretch,
        })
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

#[cfg(test)]
impl DrawCommand {
    /// The same command further right and down.
    pub fn offset(mut self, dx: f32, dy: f32) -> Self {
        let (Self::RoundedRect { rect, .. }
        | Self::Text { rect, .. }
        | Self::RoundedRectOutline { rect, .. }
        | Self::Shadow { rect, .. }
        | Self::Arc { rect, .. }
        | Self::Image { rect, .. }) = &mut self;
        *rect = rect.offset(dx, dy);
        self
    }
}
