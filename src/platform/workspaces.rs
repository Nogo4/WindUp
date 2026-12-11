//! Carries out the workspace model on real windows: hides and shows them, moves them between
//! monitors, keeps a special workspace on top. Everything is put back on a clean stop (`Drop`)
//! and, after a crash, at the next start (`recovery`).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::transition::{Motion, Plan, Slide};
use crate::config::{MonitorRef, SwitchStyle, WorkspacesConfig};
use crate::model::{
    Effect, Event, Monitor, Rule, Target, WindowId, WindowInfo, WorkspaceInfo, Workspaces,
};

use super::recovery::{self, Change, Entry};
use super::{display, window};

pub struct WorkspaceManager {
    model: Workspaces,
    config: WorkspacesConfig,
    /// Left to right.
    monitors: Vec<Monitor>,
    /// Hidden by WindUp, with the windows they own that were hidden along.
    hidden: HashMap<WindowId, Vec<WindowId>>,
    /// Made topmost by WindUp (special workspace).
    topmost: HashSet<WindowId>,
    /// Shown or hidden by WindUp without DWM's animation, until Windows reports it done.
    quiet: HashSet<WindowId>,
    /// The focus WindUp just gave the desktop, not a click from the user on it.
    desktop_focus_expected: bool,
    last_info: Vec<WorkspaceInfo>,
    /// The slide playing, with the windows to hide when it is over.
    slide: Option<PendingSlide>,
    next_slide: u64,
}

struct PendingSlide {
    id: u64,
    slide: Slide,
    /// Hides and topmost changes, done when the slide is over.
    later: Vec<Effect>,
}

impl WorkspaceManager {
    /// Takes every application window on screen into the workspace of its monitor.
    pub fn start(config: WorkspacesConfig) -> Self {
        recovery::restore_previous();
        let mut manager = Self {
            model: Workspaces::new(config.back_and_forth),
            config,
            monitors: Vec::new(),
            hidden: HashMap::new(),
            topmost: HashSet::new(),
            quiet: HashSet::new(),
            desktop_focus_expected: false,
            last_info: Vec::new(),
            slide: None,
            next_slide: 0,
        };
        manager.set_monitors(display::monitors_left_to_right());
        for hwnd in window::top_level_windows() {
            let id = window::id(hwnd);
            if window::is_task_window(hwnd) {
                manager.add(id);
            }
        }
        if let Some(focused) = window::foreground() {
            manager.model.focus(window::id(focused));
        }
        manager
    }

    /// The workspaces for the bar, when they changed since the last call.
    pub fn changed_info(&mut self) -> Option<Event> {
        let info = self.model.info();
        if info == self.last_info {
            return None;
        }
        self.last_info = info.clone();
        Some(Event::Workspaces(info))
    }

    pub fn on_event(&mut self, event: &Event) {
        // The change WindUp made is done: the application's own shows and hides animate again.
        if let Event::WindowShown(WindowInfo { id, .. }) | Event::WindowHidden(id) = event
            && self.quiet.remove(id)
        {
            window::set_transitions(*id, true);
        }
        match event {
            Event::Displays(monitors) => self.set_monitors(monitors.clone()),
            Event::SlideDone(id) if self.slide.as_ref().is_some_and(|s| s.id == *id) => {
                self.end_slide();
            }
            Event::WindowShown(info) => {
                if let Some(owned) = self.hidden.remove(&info.id) {
                    // Its application showed it again by itself: it joins what is on screen
                    // rather than being hidden again, which could turn into a fight.
                    log::info!("{:?} showed itself while on a hidden workspace", info.id);
                    self.save_recovery();
                    self.model.remove_window(info.id);
                    // Its dialogs come back with it: forgotten here, they would stay hidden
                    // even after WindUp stops.
                    for window in owned {
                        window::show(window);
                    }
                }
                self.add_if_managed(info.id);
            }
            // Chromium and Electron windows are shown, named and focused while still cloaked
            // (until their first paint), so none of those events can take them in: uncloaking
            // is the first moment they qualify. Missing it left a new window out of every
            // workspace, on screen whatever was switched.
            Event::WindowTitleChanged(id, _) | Event::WindowUncloaked(id) => {
                self.add_if_managed(*id)
            }
            // The bar's list is rescanned periodically: any window it shows that the events
            // above missed joins a workspace anyway, so the two never disagree for long.
            Event::Tasks(tasks) => {
                for task in tasks {
                    self.add_if_managed(task.window);
                }
            }
            // Hidden by its application, unless WindUp did it.
            Event::WindowHidden(id) if !self.hidden.contains_key(id) => {
                self.model.remove_window(*id)
            }
            Event::WindowDestroyed(id) => {
                self.hidden.remove(id);
                self.quiet.remove(id);
                self.topmost.remove(id);
                self.model.remove_window(*id);
                self.save_recovery();
            }
            Event::WindowFocused(info) => {
                self.add_if_managed(info.id);
                if self.model.contains(info.id) {
                    self.model.focus(info.id);
                } else if std::mem::take(&mut self.desktop_focus_expected) {
                    // WindUp gave the focus away itself: the model already knows the monitor.
                } else if let Some(monitor) = display::monitor_name_at_cursor() {
                    self.model.focus_monitor(&monitor);
                }
            }
            // Any move, not only the user's drags: Win+Shift+Arrow, snapping, WindUp's own
            // `move`/`place` binds and applications placing themselves start no move-size loop,
            // and a window left in its old monitor's workspace would be hidden or kept there by
            // switches made on the other monitor. WindUp's own switches move windows to the
            // monitor they already belong to, so this changes nothing for them.
            Event::WindowMoved(id, _) | Event::WindowMoveEnded(id) if self.model.contains(*id) => {
                if let Some(monitor) = display::monitor_name_of(window::hwnd(*id)) {
                    self.model.window_on_monitor(*id, &monitor);
                }
            }
            Event::WindowFlash(id) => self.model.flash(*id),
            _ => {}
        }
    }

    /// A bind: the monitor under the mouse switches, not the one with the keyboard focus. With
    /// several screens the user looks where the pointer is, and the focus often stays behind on
    /// a window of another screen.
    pub fn workspace(&mut self, target: Target) {
        let before = self.model.shown().clone();
        let effects = match display::monitor_name_at_cursor() {
            Some(monitor) => self.model.workspace_on(&monitor, target),
            None => self.model.workspace(target),
        };
        self.switch(before, effects);
    }

    /// A click in the bar of `monitor`.
    pub fn workspace_on(&mut self, monitor: &str, target: Target) {
        let before = self.model.shown().clone();
        let effects = self.model.workspace_on(monitor, target);
        self.switch(before, effects);
    }

    pub fn move_to_workspace(&mut self, target: Target, follow: bool) {
        let before = self.model.shown().clone();
        let effects = self.model.move_to_workspace(target, follow);
        self.switch(before, effects);
    }

    /// Runs the effects, animated when exactly one monitor changed workspace.
    fn switch(&mut self, before: HashMap<String, u32>, effects: Vec<Effect>) {
        self.end_slide();
        let changed: Vec<(String, Option<u32>, u32)> = self
            .model
            .shown()
            .iter()
            .filter(|(monitor, number)| before.get(*monitor) != Some(number))
            .map(|(monitor, number)| (monitor.clone(), before.get(monitor).copied(), *number))
            .collect();
        let [(monitor, old, new)] = changed.as_slice() else {
            return self.run(effects);
        };
        // A higher workspace comes from the right (or below), as in Hyprland.
        let direction = if old.is_some_and(|old| old > *new) {
            -1.0
        } else {
            1.0
        };
        let style = self.config.animation.style;
        self.animate(&monitor.clone(), style, direction, effects);
    }

    pub fn toggle_special(&mut self, name: &str) {
        self.end_slide();
        let before = self.model.special_shown().clone();
        let effects = self.model.toggle_special(name);
        let after = self.model.special_shown();
        // Opened or closed over one monitor; moved from another monitor, it just jumps.
        let changed: Vec<&String> = before
            .keys()
            .chain(after.keys())
            .filter(|m| before.get(*m) != after.get(*m))
            .collect();
        let [monitor] = changed.as_slice() else {
            return self.run(effects);
        };
        let monitor = (*monitor).clone();
        // Opening comes down from the top (or in from the left); closing goes back.
        let direction = if after.contains_key(&monitor) {
            -1.0
        } else {
            1.0
        };
        let style = self.config.animation.special;
        self.animate(&monitor, style, direction, effects);
    }

    /// Runs the effects of a change on one monitor, animated in `style`. The incoming windows
    /// are shown under the slide's cover at once, and get the focus; the outgoing ones stay on
    /// screen until the slide is over, as a hidden window's thumbnail is empty. Topmost changes
    /// wait for the end too: a window made topmost now would come over the cover.
    fn animate(&mut self, monitor: &str, style: SwitchStyle, direction: f32, effects: Vec<Effect>) {
        let motion = match style {
            SwitchStyle::Slide => Motion::Horizontal,
            SwitchStyle::SlideVertical => Motion::Vertical,
            SwitchStyle::Fade => Motion::Fade,
            SwitchStyle::None => return self.run(effects),
        };
        let animation = self.config.animation.clone();
        let Some(bounds) = self.monitor(monitor).map(|m| m.bounds) else {
            return self.run(effects);
        };
        let (mut now, mut later) = (Vec::new(), Vec::new());
        let (mut incoming, mut outgoing, mut raise) = (Vec::new(), Vec::new(), Vec::new());
        for effect in effects {
            match effect {
                Effect::Show(id, _) => {
                    incoming.push(id);
                    now.push(effect);
                }
                Effect::Hide(id) => {
                    outgoing.push(id);
                    later.push(effect);
                }
                Effect::Topmost(id, raised) => {
                    if raised {
                        raise.push(id);
                    }
                    later.push(effect);
                }
                Effect::Focus(_) | Effect::FocusMonitor(_) => now.push(effect),
            }
        }
        // Nothing would move: no cover for an empty workspace going to another empty one.
        if animation.duration == 0 || (incoming.is_empty() && outgoing.is_empty()) {
            self.run(now);
            return self.run(later);
        }
        self.next_slide += 1;
        let plan = Plan {
            id: self.next_slide,
            monitor: bounds,
            outgoing,
            incoming,
            raise,
            motion,
            direction,
            duration: Duration::from_millis(animation.duration),
            easing: animation.easing,
        };
        let Some(slide) = Slide::start(plan) else {
            self.run(now);
            return self.run(later);
        };
        // The focus goes to the new workspace at once: typing right after the key lands there.
        self.run(now);
        self.slide = Some(PendingSlide {
            id: self.next_slide,
            slide,
            later,
        });
    }

    /// Carries out what the running slide kept for its end, ending the slide if it still plays.
    fn end_slide(&mut self) {
        if let Some(pending) = self.slide.take() {
            pending.slide.cancel();
            self.run(pending.later);
        }
    }

    fn add_if_managed(&mut self, id: WindowId) {
        if !self.model.contains(id) && window::is_task_window_id(id) {
            self.add(id);
        }
    }

    fn add(&mut self, id: WindowId) {
        let monitor = display::monitor_name_of(window::hwnd(id)).unwrap_or_default();
        self.model.add_window(id, &monitor);
    }

    fn set_monitors(&mut self, mut monitors: Vec<Monitor>) {
        // Left to right, as the config counts them (events list them by name).
        monitors.sort_by_key(|m| (m.bounds.left, m.bounds.top));
        let rules = self
            .config
            .rule
            .iter()
            .filter_map(|rule| {
                let monitor = match &rule.monitor {
                    None => None,
                    // A rule for a monitor that is not plugged in does not apply to the others.
                    Some(MonitorRef::Index(i)) => Some(
                        monitors
                            .get((*i as usize).wrapping_sub(1))
                            .map(|m| m.name.clone())?,
                    ),
                    Some(MonitorRef::Name(name)) => Some(name.clone()),
                };
                Some(Rule {
                    workspace: rule.workspace,
                    monitor,
                    persistent: rule.persistent,
                })
            })
            .collect();
        let names = monitors.iter().map(|m| m.name.clone()).collect();
        self.monitors = monitors;
        let effects = self.model.set_monitors(names, rules);
        self.run(effects);
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            log::debug!("workspaces: {effect:?}");
            match effect {
                Effect::Hide(id) => self.hide(id),
                Effect::Show(id, monitor) => self.show(id, &monitor),
                Effect::Focus(id) => window::force_focus(id),
                Effect::FocusMonitor(monitor) => {
                    // No window there: the desktop takes the focus, so that no hidden window
                    // keeps it and Windows does not hand it to a window of another monitor.
                    self.desktop_focus_expected = true;
                    window::focus_desktop();
                    if self.config.warp_cursor
                        && let Some(m) = self.monitor(&monitor)
                    {
                        display::warp_cursor(m.work_area);
                    }
                }
                Effect::Topmost(id, true) => {
                    // A window that is topmost by itself stays so when the workspace closes.
                    if !window::is_topmost(id) {
                        self.topmost.insert(id);
                        self.save_recovery();
                        window::set_topmost(id, true);
                    }
                }
                Effect::Topmost(id, false) => {
                    if self.topmost.remove(&id) {
                        window::set_topmost(id, false);
                        self.save_recovery();
                    }
                }
            }
        }
    }

    fn hide(&mut self, id: WindowId) {
        if self.hidden.contains_key(&id) || !window::exists(id) {
            return;
        }
        let owned = window::owned_windows(id);
        self.hidden.insert(id, owned.clone());
        // Written before hiding: a crash right after must still find the window.
        self.save_recovery();
        for window in owned.into_iter().chain([id]) {
            self.quietly(window, false);
            window::hide(window);
        }
    }

    fn show(&mut self, id: WindowId, monitor: &str) {
        let owned = self.hidden.remove(&id);
        if owned.is_some() {
            self.save_recovery();
        }
        let current = display::monitor_name_of(window::hwnd(id));
        if current.as_deref() != Some(monitor)
            && let (Some(from), Some(to)) = (
                current.and_then(|name| self.monitor(&name)),
                self.monitor(monitor),
            )
        {
            window::move_to_monitor(id, from.work_area, to.work_area);
        }
        for window in [id].into_iter().chain(owned.unwrap_or_default()) {
            self.quietly(window, true);
            window::show(window);
        }
    }

    /// Turns DWM's animation off for a window WindUp is about to show or hide, if its
    /// visibility really changes: otherwise no event would come to turn it on again.
    fn quietly(&mut self, window: WindowId, showing: bool) {
        if window::is_visible(window::hwnd(window)) != showing && self.quiet.insert(window) {
            window::set_transitions(window, false);
        }
    }

    fn monitor(&self, name: &str) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.name == name)
    }

    fn save_recovery(&self) {
        let entry = |change, window: WindowId| Entry {
            change,
            window,
            process: window::process_id_of(window),
        };
        let hidden = self
            .hidden
            .iter()
            .flat_map(|(id, owned)| [*id].into_iter().chain(owned.iter().copied()))
            .map(|w| entry(Change::Hidden, w));
        let topmost = self.topmost.iter().map(|&w| entry(Change::Topmost, w));
        recovery::save(&hidden.chain(topmost).collect::<Vec<_>>());
    }
}

impl Drop for WorkspaceManager {
    /// Every window comes back where it is, on the workspace shown at the time.
    fn drop(&mut self) {
        for id in std::mem::take(&mut self.topmost) {
            window::set_topmost(id, false);
        }
        for (id, owned) in std::mem::take(&mut self.hidden) {
            for window in [id].into_iter().chain(owned) {
                window::show(window);
            }
        }
        for id in std::mem::take(&mut self.quiet) {
            window::set_transitions(id, true);
        }
        recovery::save(&[]);
        log::info!("workspaces: every hidden window shown again");
    }
}
