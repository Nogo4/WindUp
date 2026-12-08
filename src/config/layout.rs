//! Where a component sits and how big it is: the same keys for every component.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

/// A width or a height, in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// As much as the content needs.
    Auto,
    Fixed(f32),
}

/// The screen edge a full-width element sits against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edge {
    Top,
    Bottom,
}
