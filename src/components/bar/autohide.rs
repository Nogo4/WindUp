//! Puts the bar away when the pointer leaves it, and brings it back when the pointer reaches
//! the screen edge it sits against.

use std::time::Duration;

use crate::config::{AutohideConfig, Edge, HideMode};
use crate::model::{PixelRect, Point, State};

pub struct AutoHide {
    /// The pointer at the edge brings the bar back.
    edge_trigger: bool,
    /// Out whenever no window covers it.
    overlap: bool,
    show_delay: Duration,
    hide_delay: Duration,
    /// The monitor, in physical pixels like the pointer.
    monitor: PixelRect,
    edge: Edge,
    shown: bool,
    /// The pointer is over the bar's layer.
    inside: bool,
    /// The pointer touches the screen edge.
    at_edge: bool,
    /// A window reaches into where the bar is.
    covered: bool,
    /// Time left before `shown` changes to what is wanted.
    wait: Option<Duration>,
}

impl AutoHide {
    /// Starts shown, then goes away after the hide delay unless the pointer comes over it.
    pub fn new(config: &AutohideConfig, monitor: PixelRect, edge: Edge) -> Self {
        let mut autohide = Self {
            edge_trigger: config.edge,
            overlap: config.mode == HideMode::Overlap,
            show_delay: Duration::from_millis(config.show_delay),
            hide_delay: Duration::from_millis(config.hide_delay),
            monitor,
            edge,
            shown: true,
            inside: false,
            at_edge: false,
            covered: false,
            wait: None,
        };
        autohide.settle();
        autohide
    }

    pub fn hidden(&self) -> bool {
        !self.shown
    }

    pub fn waiting(&self) -> bool {
        self.wait.is_some()
    }

    /// Reads the pointer and, with `overlap`, whether a window reaches into `zone`: where the
    /// bar is, in physical pixels. Returns whether a wait started, which needs frames to count
    /// down.
    pub fn update(&mut self, state: &State, zone: PixelRect) -> bool {
        self.covered = self.overlap && state.window_areas.iter().any(|&a| intersects(a, zone));
        self.at_edge = self.edge_trigger
            && state
                .cursor
                .is_some_and(|cursor| touches(self.monitor, self.edge, cursor));
        let waited = self.waiting();
        self.settle();
        !waited && self.waiting()
    }

    /// The pointer moved over the layer (`true`) or left it.
    pub fn pointer(&mut self, inside: bool) {
        self.inside = inside;
        self.settle();
    }

    /// Goes away at once, whatever the pointer does until it moves again.
    pub fn hide_now(&mut self) {
        self.shown = false;
        self.wait = None;
        // Its layer lets clicks through from now on: it will not hear the pointer leave.
        self.inside = false;
        self.at_edge = false;
    }

    /// Counts the wait down. Returns whether the bar was put away or brought back.
    pub fn step(&mut self, elapsed: Duration) -> bool {
        let Some(left) = self.wait else {
            return false;
        };
        if elapsed < left {
            self.wait = Some(left - elapsed);
            return false;
        }
        self.wait = None;
        self.shown = !self.shown;
        true
    }

    fn wanted(&self) -> bool {
        self.inside || self.at_edge || (self.overlap && !self.covered)
    }

    /// Starts the wait when what is wanted differs from what is shown, cancels it otherwise. A
    /// wait already running keeps counting: moving along the edge does not restart it.
    fn settle(&mut self) {
        if self.wanted() == self.shown {
            self.wait = None;
        } else if self.wait.is_none() {
            self.wait = Some(if self.wanted() {
                self.show_delay
            } else {
                self.hide_delay
            });
        }
    }
}

fn intersects(a: PixelRect, b: PixelRect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether the pointer is on the outermost row of pixels of `monitor` along `edge`: where it
/// stops when pushed against the edge.
fn touches(monitor: PixelRect, edge: Edge, at: Point) -> bool {
    let along = (monitor.left..monitor.right).contains(&at.x);
    along
        && match edge {
            Edge::Top => at.y <= monitor.top,
            Edge::Bottom => at.y >= monitor.bottom - 1,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HideMode;

    const MONITOR: PixelRect = PixelRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn autohide() -> AutoHide {
        let config = AutohideConfig {
            mode: HideMode::Always,
            show_delay: 100,
            hide_delay: 500,
            ..AutohideConfig::default()
        };
        AutoHide::new(&config, MONITOR, Edge::Bottom)
    }

    /// The bar: 600 px wide along the bottom, 48 deep.
    const ZONE: PixelRect = PixelRect {
        left: 660,
        top: 1032,
        right: 1260,
        bottom: 1080,
    };

    fn cursor(x: i32, y: i32) -> State {
        State {
            cursor: Some(Point { x, y }),
            ..State::default()
        }
    }

    const MS: fn(u64) -> Duration = Duration::from_millis;

    impl AutoHide {
        fn update_at(&mut self, state: &State) -> bool {
            self.update(state, ZONE)
        }
    }

    #[test]
    fn goes_away_after_the_hide_delay() {
        let mut bar = autohide();
        assert!(!bar.hidden() && bar.waiting());
        assert!(!bar.step(MS(400)));
        assert!(bar.step(MS(100)));
        assert!(bar.hidden() && !bar.waiting());
    }

    #[test]
    fn comes_back_when_the_pointer_rests_at_the_edge() {
        let mut bar = autohide();
        bar.step(MS(500));
        assert!(bar.update_at(&cursor(900, 1079)), "a wait starts");
        assert!(!bar.step(MS(50)));
        // Moving along the edge keeps the wait going.
        assert!(!bar.update_at(&cursor(950, 1079)));
        assert!(bar.step(MS(50)));
        assert!(!bar.hidden());
    }

    #[test]
    fn leaving_the_edge_early_cancels() {
        let mut bar = autohide();
        bar.step(MS(500));
        bar.update_at(&cursor(900, 1079));
        bar.update_at(&cursor(900, 1000));
        assert!(!bar.waiting());
        assert!(!bar.step(MS(1000)));
        assert!(bar.hidden());
    }

    #[test]
    fn stays_while_the_pointer_is_over_it() {
        let mut bar = autohide();
        bar.pointer(true);
        assert!(!bar.waiting());
        bar.pointer(false);
        assert!(bar.waiting());
    }

    #[test]
    fn overlap_hides_only_while_a_window_covers_it() {
        let config = AutohideConfig {
            mode: HideMode::Overlap,
            hide_delay: 0,
            show_delay: 0,
            ..AutohideConfig::default()
        };
        let mut bar = AutoHide::new(&config, MONITOR, Edge::Bottom);
        assert!(!bar.waiting(), "nothing covers it");
        let windows = |areas: Vec<PixelRect>| State {
            window_areas: areas,
            ..State::default()
        };
        let beside = PixelRect {
            left: 0,
            top: 0,
            right: 600,
            bottom: 1080,
        };
        assert!(!bar.update(&windows(vec![beside]), ZONE));
        let maximized = PixelRect {
            right: 1920,
            ..beside
        };
        assert!(bar.update(&windows(vec![beside, maximized]), ZONE));
        bar.step(Duration::ZERO);
        assert!(bar.hidden());
        bar.update(&windows(vec![beside]), ZONE);
        bar.step(Duration::ZERO);
        assert!(!bar.hidden());
    }

    #[test]
    fn hide_now_forgets_the_pointer() {
        let mut bar = autohide();
        bar.pointer(true);
        bar.hide_now();
        assert!(bar.hidden() && !bar.waiting());
        assert!(!bar.step(MS(1000)));
    }

    #[test]
    fn only_the_edge_of_its_own_monitor_counts() {
        let mut bar = autohide();
        bar.step(MS(500));
        assert!(!bar.update_at(&cursor(2500, 1079)));
        assert!(!bar.update_at(&cursor(900, 0)));
        let config = AutohideConfig {
            edge: false,
            ..AutohideConfig::default()
        };
        let mut no_edge = AutoHide::new(&config, MONITOR, Edge::Bottom);
        no_edge.step(MS(600));
        assert!(!no_edge.update_at(&cursor(900, 1079)));
    }
}
