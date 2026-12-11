//! Where a bind puts the focused window. Pure: rectangles are physical pixels, the visible frame
//! of the window and the work area of its monitor.

use super::PixelRect;

/// A distance from the config.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    /// In DIPs, like every size in the config: the same on screens of any scale.
    Pixels(f32),
    /// Of the work area's width (for x and width) or height (for y and height).
    Percent(f32),
}

impl Amount {
    fn resolve(self, along: i32, scale: f32) -> i32 {
        match self {
            Amount::Pixels(value) => (value * scale).round() as i32,
            Amount::Percent(share) => (along as f32 * share / 100.0).round() as i32,
        }
    }
}

/// What a placement bind does to the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// The top-left corner, from the work area's top-left corner.
    MoveTo {
        x: Amount,
        y: Amount,
    },
    MoveBy {
        dx: Amount,
        dy: Amount,
    },
    /// The top-left corner stays where it is.
    ResizeTo {
        width: Amount,
        height: Amount,
    },
    ResizeBy {
        dw: Amount,
        dh: Amount,
    },
    /// Position and size at once.
    Place {
        x: Amount,
        y: Amount,
        width: Amount,
        height: Amount,
    },
}

impl Placement {
    /// `scale` is the monitor's physical pixels per DIP. The result is not kept on screen: a
    /// bind may push a window partly out of it on purpose.
    pub fn apply(&self, window: PixelRect, area: PixelRect, scale: f32) -> PixelRect {
        let (area_w, area_h) = (area.right - area.left, area.bottom - area.top);
        let x = |amount: Amount| amount.resolve(area_w, scale);
        let y = |amount: Amount| amount.resolve(area_h, scale);
        let (width, height) = (window.right - window.left, window.bottom - window.top);
        let (left, top, width, height) = match *self {
            Placement::MoveTo { x: to_x, y: to_y } => {
                (area.left + x(to_x), area.top + y(to_y), width, height)
            }
            Placement::MoveBy { dx, dy } => {
                (window.left + x(dx), window.top + y(dy), width, height)
            }
            Placement::ResizeTo {
                width: to_w,
                height: to_h,
            } => (window.left, window.top, x(to_w), y(to_h)),
            Placement::ResizeBy { dw, dh } => {
                (window.left, window.top, width + x(dw), height + y(dh))
            }
            Placement::Place {
                x: to_x,
                y: to_y,
                width: to_w,
                height: to_h,
            } => (area.left + x(to_x), area.top + y(to_y), x(to_w), y(to_h)),
        };
        // Windows enforces each window's own minimum; this only keeps the rectangle valid.
        let (width, height) = (width.max(1), height.max(1));
        PixelRect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Amount::{Percent, Pixels};

    /// A second monitor right of a 2560 px one, with a 48 px bar at the bottom.
    const AREA: PixelRect = PixelRect {
        left: 2560,
        top: 0,
        right: 4480,
        bottom: 1032,
    };
    const WINDOW: PixelRect = PixelRect {
        left: 2700,
        top: 100,
        right: 3500,
        bottom: 700,
    };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> PixelRect {
        PixelRect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn places_by_shares_of_the_work_area() {
        let left_half = Placement::Place {
            x: Percent(0.0),
            y: Percent(0.0),
            width: Percent(50.0),
            height: Percent(100.0),
        };
        assert_eq!(
            left_half.apply(WINDOW, AREA, 1.0),
            rect(2560, 0, 3520, 1032)
        );
    }

    #[test]
    fn pixels_follow_the_monitor_scale() {
        let nudge = Placement::MoveBy {
            dx: Pixels(40.0),
            dy: Pixels(-10.0),
        };
        assert_eq!(nudge.apply(WINDOW, AREA, 1.5), rect(2760, 85, 3560, 685));
    }

    #[test]
    fn moves_relative_to_the_work_area_and_keeps_the_size() {
        let to = Placement::MoveTo {
            x: Pixels(0.0),
            y: Percent(50.0),
        };
        assert_eq!(to.apply(WINDOW, AREA, 1.0), rect(2560, 516, 3360, 1116));
    }

    #[test]
    fn resizes_from_the_top_left_corner() {
        let grow = Placement::ResizeBy {
            dw: Percent(10.0),
            dh: Pixels(20.0),
        };
        assert_eq!(grow.apply(WINDOW, AREA, 1.0), rect(2700, 100, 3692, 720));
        let set = Placement::ResizeTo {
            width: Pixels(400.0),
            height: Percent(50.0),
        };
        assert_eq!(set.apply(WINDOW, AREA, 2.0), rect(2700, 100, 3500, 616));
    }

    #[test]
    fn never_gives_an_empty_rectangle() {
        let shrink = Placement::ResizeBy {
            dw: Pixels(-5000.0),
            dh: Pixels(-5000.0),
        };
        assert_eq!(shrink.apply(WINDOW, AREA, 1.0), rect(2700, 100, 2701, 101));
    }
}
