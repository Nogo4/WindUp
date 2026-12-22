use crate::model::Monitor;

/// A monitor as components see it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Its bounds in its own DIPs: physical pixels over `scale`. The DIPs of two monitors at
    /// different scales cannot be compared with one another.
    pub bounds: Rect,
    /// Physical pixels per DIP.
    pub scale: f32,
}

impl Screen {
    pub fn of(monitor: &Monitor) -> Self {
        let scale = monitor.dpi as f32 / 96.0;
        let bounds = monitor.bounds;
        Self {
            bounds: Rect {
                x: bounds.left as f32 / scale,
                y: bounds.top as f32 / scale,
                width: (bounds.right - bounds.left) as f32 / scale,
                height: (bounds.bottom - bounds.top) as f32 / scale,
            },
            scale,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
