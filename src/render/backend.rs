use std::time::Duration;

use super::{Animation, LayerInput, Rect, Scene, Size, TextStyle};

/// A surface on screen owned by the backend (with DirectComposition: a window and its visual).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// Clicks go through it to the windows underneath.
    Passive,
    /// Gets pointer input, but never takes the focus from the user's window.
    Interactive,
    /// Takes the focus while it is shown, to get keys and to hear when the user clicks
    /// elsewhere (a menu). The window that had it gets it back if the popup is removed while
    /// still focused.
    Popup,
}

pub trait Backend: TextMeasurer {
    /// Creates a layer covering `bounds`, in the DIPs of its monitor: `scale` physical pixels
    /// each, for as long as the layer lives.
    fn create_layer(
        &mut self,
        bounds: Rect,
        scale: f32,
        kind: LayerKind,
    ) -> anyhow::Result<LayerId>;
    /// Moves the layer to `bounds`, in the same DIPs, resizing it if needed. What it showed may be
    /// lost: draw it again before the next commit.
    fn resize_layer(&mut self, layer: LayerId, bounds: Rect) -> anyhow::Result<()>;
    /// Takes the layer off the screen. Its id may be given to a new layer.
    fn remove_layer(&mut self, layer: LayerId);
    /// Lets clicks go through the layer to the windows underneath, or catches them again.
    fn set_passive(&mut self, layer: LayerId, passive: bool);
    fn draw(&mut self, layer: LayerId, scene: &Scene) -> anyhow::Result<()>;
    fn animate(&mut self, layer: LayerId, animation: &Animation) -> anyhow::Result<()>;
    /// Makes every change since the last commit visible at once.
    fn commit(&mut self) -> anyhow::Result<()>;
    /// What happened over interactive layers since the last call, oldest first.
    fn take_input(&mut self) -> Vec<(LayerId, LayerInput)>;
    /// Sends `InputKind::Timer` to the layer after `delay`, replacing its pending timer.
    fn set_timer(&mut self, layer: LayerId, delay: Duration);
    /// Sends `InputKind::Frame` to the layer once the screen shows its next frame.
    fn request_frame(&mut self, layer: LayerId);
}

/// Only the graphics library knows how wide a text will be, but components need it for layout.
pub trait TextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size>;
}
