//! What a shape is filled with and how its box is dressed: gradients, corners, shadows.

use super::{Color, Rect};

/// The most colors a gradient can have. A fixed number keeps `Paint` as cheap to copy as a
/// plain color, which is how components pass it around.
pub const MAX_STOPS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// From 0 (where the gradient starts) to 1.
    pub at: f32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stops {
    list: [Stop; MAX_STOPS],
    len: usize,
}

impl Stops {
    /// `None` unless there are 2 to `MAX_STOPS` of them.
    pub fn new(stops: &[Stop]) -> Option<Self> {
        if !(2..=MAX_STOPS).contains(&stops.len()) {
            return None;
        }
        // The unused places are all the same, so that comparing two gradients stays right.
        let unused = Stop {
            at: 0.0,
            color: Color::rgba(0, 0, 0, 0.0),
        };
        let mut list = [unused; MAX_STOPS];
        list[..stops.len()].copy_from_slice(stops);
        Some(Self {
            list,
            len: stops.len(),
        })
    }

    pub fn as_slice(&self) -> &[Stop] {
        &self.list[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// `angle` in degrees, as in CSS: 0 goes up, 90 to the right.
    Linear {
        angle: f32,
        stops: Stops,
    },
    /// From the center of the shape to its edges.
    Radial {
        stops: Stops,
    },
}

impl From<Color> for Paint {
    fn from(color: Color) -> Self {
        Paint::Solid(color)
    }
}

impl PartialEq<Color> for Paint {
    fn eq(&self, other: &Color) -> bool {
        *self == Paint::Solid(*other)
    }
}

/// Where a gradient at `angle` starts and ends so that its first and last colors land exactly
/// on the corners of `rect`, as in CSS.
pub fn linear_ends(rect: Rect, angle: f32) -> ((f32, f32), (f32, f32)) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = (rect.width * sin.abs() + rect.height * cos.abs()) / 2.0;
    let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    (
        (center.0 - sin * half, center.1 + cos * half),
        (center.0 + sin * half, center.1 - cos * half),
    )
}

/// The radius of each corner of a box, in DIPs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl From<f32> for Corners {
    fn from(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }
}

impl Corners {
    fn map(self, f: impl Fn(f32) -> f32) -> Self {
        Self {
            top_left: f(self.top_left),
            top_right: f(self.top_right),
            bottom_right: f(self.bottom_right),
            bottom_left: f(self.bottom_left),
        }
    }

    /// The corners of a box that is `by` larger on each side (smaller if negative). A square
    /// corner stays square.
    pub fn grow(self, by: f32) -> Self {
        self.map(|r| if r > 0.0 { (r + by).max(0.0) } else { 0.0 })
    }

    /// No more than half of the shorter side: the corners of a box cannot overlap.
    pub fn fit(self, rect: Rect) -> Self {
        let most = (rect.width.min(rect.height) / 2.0).max(0.0);
        self.map(|r| r.min(most))
    }

    /// The radius, if all four are the same.
    pub fn uniform(self) -> Option<f32> {
        (self == Self::from(self.top_left)).then_some(self.top_left)
    }
}

/// Around a box, never under it: a see-through background stays as light as without one. With
/// no offset and a bright color, it is a glow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub color: Color,
    /// How soft the edge is, as in CSS.
    pub blur: f32,
    pub x: f32,
    pub y: f32,
    /// How much larger than the box.
    pub spread: f32,
}

impl Shadow {
    /// How far the shadow reaches beyond the box: top, right, bottom, left.
    pub fn reach(&self) -> [f32; 4] {
        // The blur's bell curve is still faintly visible past `blur`; cut there, it would show
        // a straight edge.
        let around = self.blur * 1.5 + self.spread;
        [
            around - self.y,
            around + self.x,
            around + self.y,
            around - self.x,
        ]
        .map(|side| side.max(0.0).ceil())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: Rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 40.0,
    };

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn gradients_run_from_edge_to_edge() {
        let (start, end) = linear_ends(RECT, 90.0);
        assert!(near(start, (10.0, 40.0)) && near(end, (110.0, 40.0)));
        let (start, end) = linear_ends(RECT, 0.0);
        assert!(near(start, (60.0, 60.0)) && near(end, (60.0, 20.0)));
        let (start, end) = linear_ends(RECT, 180.0);
        assert!(near(start, (60.0, 20.0)) && near(end, (60.0, 60.0)));
    }

    #[test]
    fn a_gradient_has_two_to_eight_colors() {
        let stop = Stop {
            at: 0.0,
            color: Color::rgba(0, 0, 0, 1.0),
        };
        assert!(Stops::new(&[stop]).is_none());
        assert!(Stops::new(&[stop; MAX_STOPS + 1]).is_none());
        assert_eq!(Stops::new(&[stop; 3]).unwrap().as_slice().len(), 3);
    }

    #[test]
    fn corners_never_overlap_and_square_ones_stay_square() {
        let corners = Corners {
            top_left: 100.0,
            ..Corners::from(5.0)
        };
        assert_eq!(corners.fit(RECT).top_left, 20.0);
        assert_eq!(corners.fit(RECT).top_right, 5.0);
        assert_eq!(corners.uniform(), None);
        assert_eq!(Corners::from(0.0).grow(4.0), Corners::from(0.0));
        assert_eq!(Corners::from(5.0).grow(-8.0).uniform(), Some(0.0));
    }

    #[test]
    fn an_offset_shadow_reaches_further_on_one_side() {
        let shadow = Shadow {
            color: Color::rgba(0, 0, 0, 1.0),
            blur: 10.0,
            x: 0.0,
            y: 20.0,
            spread: 1.0,
        };
        assert_eq!(shadow.reach(), [0.0, 16.0, 36.0, 16.0]);
    }
}
