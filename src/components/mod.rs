//! Interface elements. They only describe what to show (`Scene`) from the `State`: no Win32,
//! no graphics library, so they are unit-tested.

pub mod bar;
pub mod cards;
pub mod clock;
pub mod launcher;
pub mod notifications;
pub mod popup;
mod slider;
pub mod widgets;

use std::time::Duration;

use crate::config::{ClickAction, Length, Position, Sides};
use crate::model::{AppId, Control, State, Topic, WindowId};
use crate::render::{AnimatedProperty, Animation, Easing, Frame, LayerInput, Rect, Scene, Size};
pub use popup::{Menu, MenuItem, MenuRequest, Tip, TooltipRequest};

/// What each kind of element (clock, bar, launcher…) does its own way.
pub trait Widget {
    /// The topics whose events can change what this widget shows.
    fn subscriptions(&self) -> &'static [Topic];
    /// What the content needs, used for the dimensions set to `auto`.
    fn natural_size(&self) -> Size;
    /// Takes in the new state. Returns whether what the widget shows changed.
    fn update(&mut self, state: &State) -> bool;
    /// Draws into `area`, in layer-local DIPs.
    fn render(&self, area: Rect) -> Scene;

    /// The blocks inside, when it is made of some, by their place in the config: `[0, 2]` is
    /// the third block of the first one. From the back to the front.
    fn blocks(&self, _area: Rect) -> Vec<(Vec<usize>, Rect)> {
        Vec::new()
    }

    /// Whether the widget reacts to the pointer. Other widgets let clicks through to the
    /// windows underneath.
    fn interactive(&self) -> bool {
        false
    }

    /// Whether it is put away: the component then slides out past its edge, as set by its
    /// `Retreat`, and lets clicks through.
    fn hidden(&self) -> bool {
        false
    }

    /// Asked to put itself away, or to come back and stay out. Returns whether it reacts.
    fn toggle_hidden(&mut self) -> bool {
        false
    }

    /// Whether it is moving towards where it should be: it then gets `InputKind::Frame` at each frame
    /// the screen shows, until it stops.
    fn animating(&self) -> bool {
        false
    }

    /// Called for pointer input over the widget's layer, `area` being where it draws.
    fn pointer(&mut self, _input: LayerInput, _area: Rect) -> Response {
        Response::default()
    }
}

/// What a widget wants done after input.
#[derive(Debug, Default, PartialEq)]
pub struct Response {
    /// What it shows changed (hover, pressed state...).
    pub redraw: bool,
    pub action: Option<Action>,
    /// Send `InputKind::Timer` after this delay, replacing the pending one.
    pub timer: Option<Duration>,
    pub tip: Tip,
    pub menu: Option<MenuRequest>,
}

/// Something only the system can do, asked for by a widget. Widgets stay free of Win32: the
/// app carries it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Bring the window to the front, restoring it if minimized.
    Focus(WindowId),
    Minimize(WindowId),
    /// Open a program, a file or a link (`ms-settings:`, `https:`...). A program that already
    /// runs gets a new instance.
    Launch(String),
    /// Change the volume, or drive the media player.
    Control(Control),
    /// Ask the window to close, as its close button would.
    Close(WindowId),
    CloseAll(Vec<WindowId>),
    Pin(AppId),
    Unpin(AppId),
    /// Move a pin to another place among the pins.
    MovePin {
        from: usize,
        to: usize,
    },
    /// Show a workspace of this monitor.
    Workspace {
        monitor: String,
        number: u32,
    },
}

impl From<ClickAction> for Action {
    fn from(action: ClickAction) -> Self {
        match action {
            ClickAction::Launch(target) => Self::Launch(target),
            ClickAction::Control(control) => Self::Control(control),
        }
    }
}

/// A slide in from the edge the component is placed against, played once when it appears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entrance {
    pub duration: Duration,
    pub easing: Easing,
}

/// How a component that puts itself away slides out and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Retreat {
    /// DIPs left on screen once away.
    pub peek: f32,
    pub duration: Duration,
    pub easing: Easing,
}

/// An element on screen. Where it sits and how big it is work the same for every kind of
/// element; what it shows is up to its widget.
pub struct Component {
    /// Names the component in the logs.
    pub name: String,
    pub position: Position,
    /// Between the component and the screen edges. Of top and bottom, only the side of the
    /// edge it is placed against counts.
    pub margin: Sides,
    /// Moves the layer from where `position` puts it, in DIPs: x to the right, y down.
    pub offset: [f32; 2],
    /// Room in the layer around the component for what it draws outside of itself (a shadow).
    pub outset: Sides,
    pub width: Length,
    pub height: Length,
    pub entrance: Option<Entrance>,
    /// `None`: it never puts itself away.
    pub retreat: Option<Retreat>,
    pub widget: Box<dyn Widget>,
}

impl Component {
    pub fn subscriptions(&self) -> &'static [Topic] {
        self.widget.subscriptions()
    }

    pub fn update(&mut self, state: &State) -> bool {
        self.widget.update(state)
    }

    pub fn render(&self) -> Scene {
        self.widget.render(self.area())
    }

    pub fn interactive(&self) -> bool {
        self.widget.interactive()
    }

    pub fn hidden(&self) -> bool {
        self.retreat.is_some() && self.widget.hidden()
    }

    pub fn toggle_hidden(&mut self) -> bool {
        self.retreat.is_some() && self.widget.toggle_hidden()
    }

    /// The slide of the layer from the offset `from` to where it is when `hidden` or not:
    /// past its edge but for the peek, or in place.
    pub fn retreat(&self, from: f32, hidden: bool) -> Option<Animation> {
        let retreat = self.retreat?;
        let mut away = (self.edge_margin() + self.size().height - retreat.peek).max(0.0);
        if retreat.peek == 0.0 {
            // Nothing is left in sight, not even its shadow.
            away += self.far_outset();
        }
        let to = match (hidden, self.at_top()) {
            (false, _) => 0.0,
            (true, true) => -away,
            (true, false) => away,
        };
        Some(Animation {
            property: AnimatedProperty::OffsetY,
            from,
            to,
            duration: retreat.duration,
            easing: retreat.easing,
        })
    }

    pub fn animating(&self) -> bool {
        self.widget.animating()
    }

    pub fn pointer(&mut self, input: LayerInput) -> Response {
        let area = self.area();
        self.widget.pointer(input, area)
    }

    pub fn size(&self) -> Size {
        let natural = self.widget.natural_size();
        Size {
            width: resolve(self.width, natural.width),
            height: resolve(self.height, natural.height),
        }
    }

    /// The layer, in screen DIPs. Each layer is a window, which clips what is drawn outside it:
    /// the layer reaches the screen edge so the entrance can slide in from beyond it, and the
    /// margin on the edge side is inside the layer.
    pub fn bounds(&self, screen: Rect) -> Rect {
        let size = self.size();
        let (margin, outset) = (self.margin, self.outset);
        let height = self.edge_room() + size.height + self.far_outset();
        let x = match self.position {
            Position::TopLeft | Position::BottomLeft => screen.x + margin.left,
            // Centered in the room the margins leave, so unequal margins move it aside.
            Position::TopCenter | Position::BottomCenter => {
                screen.x
                    + margin.left
                    + ((screen.width - margin.horizontal() - size.width) / 2.0).round()
            }
            Position::TopRight | Position::BottomRight => {
                screen.x + screen.width - margin.right - size.width
            }
        };
        // The room beyond the margin is off the screen, unless `offset` brings it back.
        let beyond = self.edge_room() - self.edge_margin();
        let y = if self.at_top() {
            screen.y - beyond
        } else {
            screen.y + screen.height + beyond - height
        };
        Rect {
            x: x + self.offset[0] - outset.left,
            y: y + self.offset[1],
            width: size.width + outset.horizontal(),
            height,
        }
    }

    /// The component itself, without the margin and the shadow its layer also holds, in screen
    /// DIPs.
    pub fn frame(&self, screen: Rect) -> Rect {
        let bounds = self.bounds(screen);
        self.area().offset(bounds.x, bounds.y)
    }

    /// The blocks inside, see `Widget::blocks`, in screen DIPs.
    pub fn blocks(&self, screen: Rect) -> Vec<(Vec<usize>, Rect)> {
        self.widget.blocks(self.frame(screen))
    }

    /// Where the widget draws, in layer-local DIPs.
    fn area(&self) -> Rect {
        let size = self.size();
        Rect {
            x: self.outset.left,
            y: if self.at_top() {
                self.edge_room()
            } else {
                self.outset.top
            },
            width: size.width,
            height: size.height,
        }
    }

    pub fn entrance(&self) -> Option<Animation> {
        let entrance = self.entrance?;
        if entrance.duration.is_zero() {
            return None;
        }
        let distance = self.edge_margin() + self.size().height + self.far_outset();
        Some(Animation {
            property: AnimatedProperty::OffsetY,
            from: if self.at_top() { -distance } else { distance },
            to: 0.0,
            duration: entrance.duration,
            easing: entrance.easing,
        })
    }

    /// Room for the shadow on the side away from the edge.
    fn far_outset(&self) -> f32 {
        if self.at_top() {
            self.outset.bottom
        } else {
            self.outset.top
        }
    }

    /// What the layer has between the component and the edge it is placed against: the margin,
    /// or more if an `offset` moves it away from there and its shadow needs it.
    fn edge_room(&self) -> f32 {
        let outset = if self.at_top() {
            self.outset.top
        } else {
            self.outset.bottom
        };
        if self.offset[1] == 0.0 {
            self.edge_margin()
        } else {
            self.edge_margin().max(outset)
        }
    }

    /// The margin between the component and the edge it is placed against.
    fn edge_margin(&self) -> f32 {
        if self.at_top() {
            self.margin.top
        } else {
            self.margin.bottom
        }
    }

    fn at_top(&self) -> bool {
        matches!(
            self.position,
            Position::TopLeft | Position::TopCenter | Position::TopRight
        )
    }
}

/// The room around a component for the shadow of `frame`.
pub fn outset(frame: &Frame) -> Sides {
    let [top, right, bottom, left] = frame.reach();
    Sides {
        top,
        bottom,
        left,
        right,
    }
}

fn resolve(length: Length, natural: f32) -> f32 {
    match length {
        Length::Auto => natural,
        Length::Fixed(value) => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows nothing and needs 80 × 20 DIPs.
    struct Blank;

    impl Widget for Blank {
        fn subscriptions(&self) -> &'static [Topic] {
            &[]
        }
        fn natural_size(&self) -> Size {
            Size {
                width: 80.0,
                height: 20.0,
            }
        }
        fn update(&mut self, _: &State) -> bool {
            false
        }
        fn render(&self, _: Rect) -> Scene {
            Scene::new()
        }
    }

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 600.0,
    };

    fn at(position: Position) -> Component {
        Component {
            name: "blank".into(),
            position,
            margin: Sides::all(10.0),
            offset: [0.0, 0.0],
            outset: Sides::default(),
            width: Length::Fixed(64.0),
            height: Length::Fixed(30.0),
            entrance: Some(Entrance {
                duration: Duration::from_millis(250),
                easing: Easing::Linear,
            }),
            retreat: None,
            widget: Box::new(Blank),
        }
    }

    #[test]
    fn auto_takes_the_natural_size() {
        let mut component = at(Position::TopLeft);
        component.width = Length::Auto;
        assert_eq!(
            component.size(),
            Size {
                width: 80.0,
                height: 30.0
            }
        );
        component.height = Length::Auto;
        assert_eq!(component.size().height, 20.0);
    }

    #[test]
    fn placed_against_the_configured_edge() {
        let width = 64.0;
        let cases = [
            (Position::TopLeft, 10.0, 0.0),
            (Position::TopCenter, (1000.0 - width) / 2.0, 0.0),
            (Position::TopRight, 1000.0 - 10.0 - width, 0.0),
            (Position::BottomLeft, 10.0, 600.0 - 40.0),
            (Position::BottomCenter, (1000.0 - width) / 2.0, 600.0 - 40.0),
            (Position::BottomRight, 1000.0 - 10.0 - width, 600.0 - 40.0),
        ];
        for (position, x, y) in cases {
            let bounds = at(position).bounds(SCREEN);
            assert_eq!(
                (bounds.x, bounds.y, bounds.width, bounds.height),
                (x, y, width, 40.0),
                "{position:?}"
            );
        }
    }

    #[test]
    fn each_side_has_its_own_margin() {
        let mut component = at(Position::BottomCenter);
        component.margin = Sides {
            top: 50.0,
            bottom: 8.0,
            left: 200.0,
            right: 0.0,
        };
        let bounds = component.bounds(SCREEN);
        // Centered between 200 and 1000; the top margin does not count at the bottom.
        assert_eq!(bounds.x, 200.0 + ((800.0 - 64.0) / 2.0_f32).round());
        assert_eq!((bounds.y, bounds.height), (600.0 - 38.0, 38.0));
        assert_eq!(component.entrance().unwrap().from, 38.0);
        component.position = Position::TopLeft;
        assert_eq!(component.bounds(SCREEN).x, 200.0);
        assert_eq!(component.area().y, 50.0);
        component.position = Position::TopRight;
        assert_eq!(component.bounds(SCREEN).x, 1000.0 - 64.0);
    }

    #[test]
    fn offset_moves_the_layer() {
        let mut component = at(Position::BottomRight);
        let before = component.bounds(SCREEN);
        component.offset = [-70.0, 5.0];
        let after = component.bounds(SCREEN);
        assert_eq!((after.x, after.y), (before.x - 70.0, before.y + 5.0));
    }

    #[test]
    fn a_shadow_makes_the_layer_larger_without_moving_the_component() {
        for position in [Position::TopLeft, Position::BottomRight] {
            for offset in [[0.0, 0.0], [5.0, 30.0]] {
                let mut component = at(position);
                component.offset = offset;
                let place = |c: &Component| c.frame(SCREEN);
                let before = place(&component);
                component.outset = Sides::all(25.0);
                assert_eq!(place(&component), before, "{position:?} {offset:?}");
                let bounds = component.bounds(SCREEN);
                assert_eq!(bounds.width, 64.0 + 50.0);
                // Off the screen, the shadow needs no room.
                let edge = if offset[1] == 0.0 { 10.0 } else { 25.0 };
                assert_eq!(bounds.height, edge + 30.0 + 25.0);
            }
        }
    }

    #[test]
    fn area_keeps_the_margin_on_the_edge_side() {
        assert_eq!(at(Position::TopCenter).area().y, 10.0);
        assert_eq!(at(Position::BottomCenter).area().y, 0.0);
    }

    #[test]
    fn slides_in_from_its_edge() {
        assert_eq!(at(Position::TopLeft).entrance().unwrap().from, -40.0);
        assert_eq!(at(Position::BottomLeft).entrance().unwrap().from, 40.0);
    }

    #[test]
    fn retreats_past_its_edge_but_for_the_peek() {
        let mut component = at(Position::BottomCenter);
        assert!(component.retreat(0.0, true).is_none(), "no retreat set");
        component.retreat = Some(Retreat {
            peek: 4.0,
            duration: Duration::from_millis(200),
            easing: Easing::Linear,
        });
        // 10 of margin and 30 high, 4 left in sight.
        assert_eq!(component.retreat(0.0, true).unwrap().to, 36.0);
        assert_eq!(component.retreat(20.0, false).unwrap().from, 20.0);
        assert_eq!(component.retreat(20.0, false).unwrap().to, 0.0);
        component.position = Position::TopLeft;
        assert_eq!(component.retreat(0.0, true).unwrap().to, -36.0);
    }

    #[test]
    fn zero_duration_disables_the_entrance() {
        let mut component = at(Position::TopLeft);
        component.entrance = Some(Entrance {
            duration: Duration::ZERO,
            easing: Easing::Linear,
        });
        assert!(component.entrance().is_none());
    }
}
