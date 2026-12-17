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

/// A length along the screen: DIPs, or a share of the room the margins leave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Span {
    Fixed(f32),
    /// Between 0 (excluded) and 100.
    Percent(f32),
}

impl Span {
    /// In DIPs, never more than `room`.
    pub fn resolve(self, room: f32) -> f32 {
        match self {
            Span::Fixed(value) => value.min(room),
            Span::Percent(share) => room * share / 100.0,
        }
    }
}

/// A width that can also follow the content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    /// As wide as the content needs.
    Auto,
    Span(Span),
}

/// Where an element shorter than its screen edge sits along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeAlign {
    /// Left.
    Start,
    Center,
    /// Right.
    End,
}

/// Room on each side of a box, in DIPs. Written in the config as one number for all four
/// sides, or as a table of the sides that are not 0: `{ bottom = 8, left = 12 }`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sides {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Sides {
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            bottom: value,
            left: value,
            right: value,
        }
    }

    /// Left and right together.
    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    /// Top and bottom together.
    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }

    pub fn smallest(&self) -> f32 {
        self.top.min(self.bottom).min(self.left).min(self.right)
    }
}

/// The screen edge a full-width element sits against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edge {
    Top,
    Bottom,
}
