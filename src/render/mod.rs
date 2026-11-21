//! Rendering, behind traits so the graphics library can be swapped. Only `dcomp/` knows about
//! Direct2D and DirectComposition.

pub mod dcomp;
mod scene;
mod types;

pub use scene::{DrawCommand, Scene};
pub use types::*;

/// A surface on screen owned by the backend (with DirectComposition: a window and its visual).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerId(pub usize);

pub trait Backend: TextMeasurer {
    /// Creates a layer covering `bounds`, in screen DIPs.
    fn create_layer(&mut self, bounds: Rect) -> anyhow::Result<LayerId>;
    fn draw(&mut self, layer: LayerId, scene: &Scene) -> anyhow::Result<()>;
    fn animate(&mut self, layer: LayerId, animation: &Animation) -> anyhow::Result<()>;
    /// Makes every change since the last commit visible at once.
    fn commit(&mut self) -> anyhow::Result<()>;
}

/// Only the graphics library knows how wide a text will be, but components need it for layout.
pub trait TextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size>;
}
