use super::{Animation, PointerInput, Rect, Scene, Size, TextStyle};

/// A surface on screen owned by the backend (with DirectComposition: a window and its visual).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerId(pub usize);

pub trait Backend: TextMeasurer {
    /// Creates a layer covering `bounds`, in screen DIPs. Clicks go through a layer to the
    /// windows underneath unless it is `interactive`.
    fn create_layer(&mut self, bounds: Rect, interactive: bool) -> anyhow::Result<LayerId>;
    fn draw(&mut self, layer: LayerId, scene: &Scene) -> anyhow::Result<()>;
    fn animate(&mut self, layer: LayerId, animation: &Animation) -> anyhow::Result<()>;
    /// Makes every change since the last commit visible at once.
    fn commit(&mut self) -> anyhow::Result<()>;
    /// What the pointer did over interactive layers since the last call, oldest first.
    fn take_input(&mut self) -> Vec<(LayerId, PointerInput)>;
}

/// Only the graphics library knows how wide a text will be, but components need it for layout.
pub trait TextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size>;
}
