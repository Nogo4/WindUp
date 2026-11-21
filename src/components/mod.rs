//! Interface elements. They only describe what to show (`Scene`) from the `State`: no Win32,
//! no graphics library, so they are unit-tested.

pub mod clock;

use crate::event::Topic;
use crate::render::{Animation, Rect, Scene};
use crate::state::State;

pub trait Component {
    /// The topics whose events can change what this component shows.
    fn subscriptions(&self) -> &'static [Topic];
    /// Where the component sits, in screen DIPs.
    fn bounds(&self, screen: Rect) -> Rect;
    fn render(&self, state: &State) -> Scene;
    /// Played once when the component appears.
    fn entrance(&self) -> Option<Animation> {
        None
    }
}
