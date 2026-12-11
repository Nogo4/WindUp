//! Carries out the workspace model on real windows: hides and shows them, moves them between
//! monitors, keeps a special workspace on top. Everything is put back on a clean stop (`Drop`)
//! and, after a crash, at the next start (`recovery`).

use std::collections::{HashMap, HashSet};

use crate::config::{MonitorRef, WorkspacesConfig};
use crate::model::{Effect, Event, Monitor, Rule, Target, WindowId, WorkspaceInfo, Workspaces};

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
    /// The focus WindUp just gave the desktop, not a click from the user on it.
    desktop_focus_expected: bool,
    last_info: Vec<WorkspaceInfo>,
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
            desktop_focus_expected: false,
            last_info: Vec::new(),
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
        match event {
            Event::Displays(monitors) => self.set_monitors(monitors.clone()),
            Event::WindowShown(info) => {
                if self.hidden.remove(&info.id).is_some() {
                    // Its application showed it again by itself: it joins what is on screen
                    // rather than being hidden again, which could turn into a fight.
                    log::info!("{:?} showed itself while on a hidden workspace", info.id);
                    self.save_recovery();
                    self.model.remove_window(info.id);
                }
                self.add_if_managed(info.id);
            }
            Event::WindowTitleChanged(id, _) => self.add_if_managed(*id),
            // Hidden by its application, unless WindUp did it.
            Event::WindowHidden(id) if !self.hidden.contains_key(id) => {
                self.model.remove_window(*id)
            }
            Event::WindowDestroyed(id) => {
                self.hidden.remove(id);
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
            // Only the user's drags: WindUp's own moves do not start a move-size loop.
            Event::WindowMoveEnded(id) => {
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
        let effects = match display::monitor_name_at_cursor() {
            Some(monitor) => self.model.workspace_on(&monitor, target),
            None => self.model.workspace(target),
        };
        self.run(effects);
    }

    /// A click in the bar of `monitor`.
    pub fn workspace_on(&mut self, monitor: &str, target: Target) {
        let effects = self.model.workspace_on(monitor, target);
        self.run(effects);
    }

    pub fn move_to_workspace(&mut self, target: Target, follow: bool) {
        let effects = self.model.move_to_workspace(target, follow);
        self.run(effects);
    }

    pub fn toggle_special(&mut self, name: &str) {
        let effects = self.model.toggle_special(name);
        self.run(effects);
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
            window::show(window);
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
        recovery::save(&[]);
        log::info!("workspaces: every hidden window shown again");
    }
}
