//! Rendering, behind traits so the graphics library can be swapped. Only `dcomp/` knows about
//! Direct2D and DirectComposition.
//!
//! Coordinates are in DIPs (1/96 inch) of the monitor a layer is on: the backend maps them to
//! physical pixels, so components never deal with screen scaling.

mod animation;
mod backend;
mod color;
pub mod dcomp;
mod geometry;
mod input;
mod paint;
mod scene;
mod text;

pub use animation::{AnimatedProperty, Animation, Easing};
pub use backend::{Backend, LayerId, LayerKind, TextMeasurer};
pub use color::Color;
pub use geometry::{Rect, Screen, Size};
pub use input::{InputKind, LayerInput, NavKey, Wheel};
pub use paint::{Corners, MAX_STOPS, Paint, Shadow, Stop, Stops, linear_ends};
pub use scene::{DrawCommand, Fit, Frame, Scene};
pub use text::{TextAlign, TextStyle};
