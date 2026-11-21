#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Part of the render vocabulary; not every variant is used by a component yet.
pub enum TextAlign {
    Leading,
    Center,
    Trailing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    /// 100 (thin) to 900 (black), 400 being regular.
    pub weight: u16,
    pub align: TextAlign,
}
