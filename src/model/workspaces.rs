//! Hyprland-style workspaces, numbered per monitor. Pure: it decides which window is shown
//! where, and answers with `Effect`s that the platform side carries out.
//!
//! Each monitor has its own workspaces 1, 2, … and shows exactly one of them. `workspace N`
//! acts on the focused monitor only: the other monitors never change behind the user's back
//! (with global numbers, a key could make another screen switch or a workspace move from one
//! screen to another, which is confusing with several screens). A special workspace opens on top
//! of a monitor's regular one. An empty workspace that is not shown ceases to exist.

use std::collections::{BTreeMap, HashMap};

use super::WindowId;

/// A monitor's device name (`\\.\DISPLAY1`).
pub type MonitorName = String;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WorkspaceId {
    Regular(MonitorName, u32),
    /// `""` is the unnamed one (`special`), anything else `special:<name>`.
    Special(String),
}

/// Where a bind sends the user or the focused window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Number(u32),
    /// The next (+1) or previous (-1) existing workspace of the monitor, wrapping around.
    Relative(i32),
    /// The workspace the monitor showed before the current one.
    Previous,
    Special(String),
}

/// A `[[workspaces.rule]]`, with its monitor already resolved to a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub workspace: u32,
    /// The monitor it applies to; every monitor when `None`.
    pub monitor: Option<MonitorName>,
    /// Kept even when empty and not shown.
    pub persistent: bool,
}

impl Rule {
    fn keeps(&self, monitor: &str, number: u32) -> bool {
        self.persistent
            && self.workspace == number
            && self.monitor.as_deref().is_none_or(|m| m == monitor)
    }
}

/// What the platform side has to do, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Hide(WindowId),
    /// Show the window on this monitor, moving it there first if it sits on another one.
    Show(WindowId, MonitorName),
    Focus(WindowId),
    /// The monitor gets the focus but has no window to give it to.
    FocusMonitor(MonitorName),
    /// Kept above the other windows while its special workspace is open.
    Topmost(WindowId, bool),
}

/// For the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub monitor: MonitorName,
    pub number: u32,
    /// Shown on its monitor.
    pub shown: bool,
    /// Shown on the focused monitor.
    pub focused: bool,
    /// A window on it asked for attention while it was hidden.
    pub urgent: bool,
    pub windows: usize,
}

#[derive(Debug, Clone, Default)]
struct Workspace {
    /// For a special workspace, the monitor it was last open on.
    monitor: MonitorName,
    windows: Vec<WindowId>,
    last_focused: Option<WindowId>,
    urgent: bool,
}

impl Workspace {
    /// The window to focus when the workspace comes up.
    fn focus_candidate(&self) -> Option<WindowId> {
        self.last_focused
            .filter(|w| self.windows.contains(w))
            .or_else(|| self.windows.last().copied())
    }
}

#[derive(Debug, Default)]
pub struct Workspaces {
    /// Left to right.
    monitors: Vec<MonitorName>,
    shown: HashMap<MonitorName, u32>,
    /// The special workspace open on each monitor, by name.
    special_open: HashMap<MonitorName, String>,
    spaces: BTreeMap<WorkspaceId, Workspace>,
    window_space: HashMap<WindowId, WorkspaceId>,
    focused_monitor: MonitorName,
    focused_window: Option<WindowId>,
    /// Per monitor, the workspace it showed before the current one.
    previous: HashMap<MonitorName, u32>,
    back_and_forth: bool,
    rules: Vec<Rule>,
}

impl Workspaces {
    pub fn new(back_and_forth: bool) -> Self {
        Self {
            back_and_forth,
            ..Self::default()
        }
    }

    /// At start and whenever monitors come, go or move. `monitors` is ordered left to right.
    pub fn set_monitors(&mut self, monitors: Vec<MonitorName>, rules: Vec<Rule>) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.rules = rules;
        let gone: Vec<MonitorName> = self
            .monitors
            .iter()
            .filter(|m| !monitors.contains(m))
            .cloned()
            .collect();
        let added: Vec<MonitorName> = monitors
            .iter()
            .filter(|m| !self.monitors.contains(m))
            .cloned()
            .collect();
        self.monitors = monitors;
        let Some(refuge) = self.monitors.first().cloned() else {
            return effects;
        };
        for monitor in &gone {
            effects.extend(self.hand_over(monitor, &refuge));
        }
        for monitor in added {
            effects.extend(self.show_on(&monitor, 1));
        }
        for monitor in self.monitors.clone() {
            for rule in self.rules.clone() {
                if rule.keeps(&monitor, rule.workspace) {
                    self.space_or_create(WorkspaceId::Regular(monitor.clone(), rule.workspace));
                }
            }
        }
        if !self.monitors.contains(&self.focused_monitor) {
            self.focused_monitor = refuge;
        }
        self.cleanup();
        effects
    }

    /// A missing monitor's workspaces join the same numbers on `refuge`: Windows has already
    /// moved their windows somewhere, so they are shown only where `refuge` shows that number.
    fn hand_over(&mut self, monitor: &str, refuge: &str) -> Vec<Effect> {
        let mut effects = Vec::new();
        let shown = self.shown.remove(monitor);
        self.previous.remove(monitor);
        if let Some(name) = self.special_open.remove(monitor) {
            let space = self.space_or_create(WorkspaceId::Special(name));
            space.monitor = refuge.to_owned();
            for &w in &space.windows {
                effects.extend([Effect::Topmost(w, false), Effect::Hide(w)]);
            }
        }
        let numbers: Vec<u32> = self
            .spaces
            .keys()
            .filter_map(|id| match id {
                WorkspaceId::Regular(m, n) if m == monitor => Some(*n),
                _ => None,
            })
            .collect();
        for number in numbers {
            let Some(old) = self
                .spaces
                .remove(&WorkspaceId::Regular(monitor.to_owned(), number))
            else {
                continue;
            };
            let to = WorkspaceId::Regular(refuge.to_owned(), number);
            let visible = self.shown.get(refuge) == Some(&number);
            for &w in &old.windows {
                self.window_space.insert(w, to.clone());
                if visible {
                    effects.push(Effect::Show(w, refuge.to_owned()));
                } else if shown == Some(number) {
                    effects.push(Effect::Hide(w));
                }
            }
            let space = self.space_or_create(to);
            space.windows.extend(old.windows);
            space.urgent |= old.urgent;
        }
        effects
    }

    /// A window to manage appeared, on this monitor. Known windows are left where they are.
    pub fn add_window(&mut self, window: WindowId, monitor: &str) {
        if self.window_space.contains_key(&window) {
            return;
        }
        let monitor = self.known_monitor(monitor);
        let id = self.visible_on(&monitor);
        self.space_or_create(id.clone()).windows.push(window);
        self.window_space.insert(window, id);
    }

    /// Whether the window is managed.
    pub fn contains(&self, window: WindowId) -> bool {
        self.window_space.contains_key(&window)
    }

    /// The window is gone, or its application hid it.
    pub fn remove_window(&mut self, window: WindowId) {
        if let Some(id) = self.window_space.remove(&window) {
            if let Some(space) = self.spaces.get_mut(&id) {
                space.windows.retain(|&w| w != window);
            }
            if self.focused_window == Some(window) {
                self.focused_window = None;
            }
            self.cleanup();
        }
    }

    /// The window now sits on this monitor. Dragged by the user onto another monitor, a visible
    /// window joins the workspace shown there. Hidden windows are not concerned.
    pub fn window_on_monitor(&mut self, window: WindowId, monitor: &str) {
        let Some(id) = self.window_space.get(&window).cloned() else {
            return;
        };
        if !self.monitors.iter().any(|m| m == monitor) {
            return;
        }
        let Some(current) = self.monitor_showing(&id) else {
            return;
        };
        if current == monitor {
            return;
        }
        let target = self.visible_on(monitor);
        self.move_between(window, &id, target);
        self.focused_monitor = monitor.to_owned();
        self.cleanup();
    }

    pub fn focus(&mut self, window: WindowId) {
        let Some(id) = self.window_space.get(&window).cloned() else {
            return;
        };
        let monitor = self.monitor_of(&id);
        if let Some(space) = self.spaces.get_mut(&id) {
            space.last_focused = Some(window);
        }
        self.focused_monitor = monitor;
        self.focused_window = Some(window);
    }

    /// The focus went to no managed window (the desktop) on this monitor.
    pub fn focus_monitor(&mut self, monitor: &str) {
        if self.monitors.iter().any(|m| m == monitor) {
            self.focused_monitor = monitor.to_owned();
        }
        self.focused_window = None;
    }

    /// A window asked for attention: its workspace is marked if it is hidden.
    pub fn flash(&mut self, window: WindowId) {
        let Some(id) = self.window_space.get(&window).cloned() else {
            return;
        };
        if self.monitor_showing(&id).is_none()
            && let Some(space) = self.spaces.get_mut(&id)
        {
            space.urgent = true;
        }
    }

    /// `workspace N`: the focused monitor shows its workspace N.
    pub fn workspace(&mut self, target: Target) -> Vec<Effect> {
        let monitor = self.focused_or_first();
        self.workspace_on(&monitor, target)
    }

    /// `monitor` shows its workspace `target` and gets the focus (a click in its bar).
    pub fn workspace_on(&mut self, monitor: &str, target: Target) -> Vec<Effect> {
        if let Target::Special(name) = target {
            return self.toggle_special(&name);
        }
        if !self.monitors.iter().any(|m| m == monitor) {
            return Vec::new();
        }
        let current = self.shown.get(monitor).copied();
        let Some(mut number) = self.resolve(&target, monitor, current) else {
            return Vec::new();
        };
        if Some(number) == current {
            match (self.back_and_forth, self.previous.get(monitor)) {
                (true, Some(&previous)) if matches!(target, Target::Number(_)) => number = previous,
                _ => {
                    // Clicking the shown workspace of another monitor still focuses it.
                    if self.focused_monitor == monitor {
                        return Vec::new();
                    }
                    self.focused_monitor = monitor.to_owned();
                    return vec![self.focus_effect(&self.regular(monitor, number), monitor)];
                }
            }
        }
        let mut effects = self.show_on(monitor, number);
        if let Some(current) = current {
            self.previous.insert(monitor.to_owned(), current);
        }
        self.focused_monitor = monitor.to_owned();
        effects.push(self.focus_effect(&self.regular(monitor, number), monitor));
        self.cleanup();
        effects
    }

    /// `move-to-workspace`: the focused window goes to the target of its monitor, and the view
    /// follows it if `follow`.
    pub fn move_to_workspace(&mut self, target: Target, follow: bool) -> Vec<Effect> {
        let Some(window) = self.focused_window else {
            return Vec::new();
        };
        let Some(from) = self.window_space.get(&window).cloned() else {
            return Vec::new();
        };
        let monitor = self.monitor_of(&from);
        let current = self.shown.get(&monitor).copied();
        let to = match &target {
            Target::Special(name) => WorkspaceId::Special(name.clone()),
            _ => match self.resolve(&target, &monitor, current) {
                Some(number) => self.regular(&monitor, number),
                None => return Vec::new(),
            },
        };
        if to == from {
            return Vec::new();
        }
        let mut effects = Vec::new();
        if matches!(from, WorkspaceId::Special(_)) {
            effects.push(Effect::Topmost(window, false));
        }
        if let WorkspaceId::Special(_) = to {
            self.space_or_create(to.clone()).monitor = monitor.clone();
        }
        self.move_between(window, &from, to.clone());
        let visible_on = self.monitor_showing(&to);
        match (&to, follow) {
            (WorkspaceId::Regular(_, number), true) if visible_on.is_none() => {
                // Showing the workspace shows the window along with it.
                effects.extend(self.workspace_on(&monitor, Target::Number(*number)));
                return effects;
            }
            (WorkspaceId::Special(name), true) if visible_on.is_none() => {
                effects.push(Effect::Hide(window));
                effects.extend(self.toggle_special(name));
                return effects;
            }
            _ => {}
        }
        match visible_on {
            Some(shown_on) => {
                effects.push(Effect::Show(window, shown_on.clone()));
                if matches!(to, WorkspaceId::Special(_)) {
                    effects.push(Effect::Topmost(window, true));
                }
                if follow {
                    self.focused_monitor = shown_on;
                    effects.push(Effect::Focus(window));
                } else {
                    effects.push(self.focus_effect(&from, &monitor));
                }
            }
            None => {
                effects.push(Effect::Hide(window));
                effects.push(self.focus_effect(&from, &monitor));
            }
        }
        self.cleanup();
        effects
    }

    /// Opens the special workspace on the focused monitor, or closes it if it is open there.
    pub fn toggle_special(&mut self, name: &str) -> Vec<Effect> {
        let monitor = self.focused_or_first();
        let mut effects = Vec::new();
        let id = WorkspaceId::Special(name.to_owned());
        if self.special_open.get(&monitor).map(String::as_str) == Some(name) {
            effects.extend(self.close_special(&monitor));
            if let Some(&number) = self.shown.get(&monitor) {
                effects.push(self.focus_effect(&self.regular(&monitor, number), &monitor));
            }
            self.cleanup();
            return effects;
        }
        // Never on two monitors at once, and one special per monitor.
        if let Some(elsewhere) = self
            .special_open
            .iter()
            .find(|(_, open)| open.as_str() == name)
            .map(|(m, _)| m.clone())
        {
            effects.extend(self.close_special(&elsewhere));
        }
        if self.special_open.contains_key(&monitor) {
            effects.extend(self.close_special(&monitor));
        }
        let space = self.space_or_create(id.clone());
        space.monitor = monitor.clone();
        let windows = space.windows.clone();
        for window in windows {
            effects.push(Effect::Show(window, monitor.clone()));
            effects.push(Effect::Topmost(window, true));
        }
        self.special_open.insert(monitor.clone(), name.to_owned());
        effects.push(self.focus_effect(&id, &monitor));
        self.cleanup();
        effects
    }

    /// The regular workspace each monitor shows.
    pub fn shown(&self) -> &HashMap<MonitorName, u32> {
        &self.shown
    }

    /// The special workspace open over each monitor, by name.
    pub fn special_shown(&self) -> &HashMap<MonitorName, String> {
        &self.special_open
    }

    /// Regular workspaces, monitor by monitor (left to right), in order, for the bars.
    pub fn info(&self) -> Vec<WorkspaceInfo> {
        let mut all: Vec<WorkspaceInfo> = self
            .spaces
            .iter()
            .filter_map(|(id, space)| match id {
                WorkspaceId::Regular(monitor, number) => {
                    let shown = self.shown.get(monitor) == Some(number);
                    Some(WorkspaceInfo {
                        monitor: monitor.clone(),
                        number: *number,
                        shown,
                        focused: shown && *monitor == self.focused_monitor,
                        urgent: space.urgent,
                        windows: space.windows.len(),
                    })
                }
                WorkspaceId::Special(_) => None,
            })
            .collect();
        let rank = |m: &str| self.monitors.iter().position(|known| known == m);
        all.sort_by_key(|info| (rank(&info.monitor), info.number));
        all
    }

    fn close_special(&mut self, monitor: &str) -> Vec<Effect> {
        let Some(name) = self.special_open.remove(monitor) else {
            return Vec::new();
        };
        let windows = self
            .spaces
            .get(&WorkspaceId::Special(name))
            .map(|s| s.windows.clone())
            .unwrap_or_default();
        windows
            .iter()
            .flat_map(|&w| [Effect::Topmost(w, false), Effect::Hide(w)])
            .collect()
    }

    /// Puts its workspace `number` on `monitor` in place of what it showed.
    fn show_on(&mut self, monitor: &str, number: u32) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(old) = self.shown.get(monitor).copied()
            && let Some(space) = self.spaces.get(&self.regular(monitor, old))
        {
            effects.extend(space.windows.iter().map(|&w| Effect::Hide(w)));
        }
        let space = self.space_or_create(self.regular(monitor, number));
        space.urgent = false;
        effects.extend(
            space
                .windows
                .iter()
                .map(|&w| Effect::Show(w, monitor.to_owned())),
        );
        self.shown.insert(monitor.to_owned(), number);
        effects
    }

    /// Moves the window's membership.
    fn move_between(&mut self, window: WindowId, from: &WorkspaceId, to: WorkspaceId) {
        if let Some(space) = self.spaces.get_mut(from) {
            space.windows.retain(|&w| w != window);
            if space.last_focused == Some(window) {
                space.last_focused = None;
            }
        }
        let space = self.space_or_create(to.clone());
        space.windows.push(window);
        space.last_focused = Some(window);
        self.window_space.insert(window, to);
    }

    fn focus_effect(&self, id: &WorkspaceId, monitor: &str) -> Effect {
        // A special workspace open over the monitor keeps the focus.
        let id = match self.special_open.get(monitor) {
            Some(name) if matches!(id, WorkspaceId::Regular(..)) => {
                WorkspaceId::Special(name.clone())
            }
            _ => id.clone(),
        };
        self.spaces
            .get(&id)
            .and_then(Workspace::focus_candidate)
            .map_or(Effect::FocusMonitor(monitor.to_owned()), Effect::Focus)
    }

    fn resolve(&self, target: &Target, monitor: &str, current: Option<u32>) -> Option<u32> {
        match *target {
            Target::Number(n) => Some(n),
            Target::Previous => self.previous.get(monitor).copied(),
            Target::Relative(step) => {
                // Already sorted: the map orders a monitor's workspaces by number.
                let existing: Vec<u32> = self
                    .spaces
                    .keys()
                    .filter_map(|id| match id {
                        WorkspaceId::Regular(m, n) if m == monitor => Some(*n),
                        _ => None,
                    })
                    .collect();
                let at = existing.iter().position(|&n| Some(n) == current)?;
                let len = existing.len() as i32;
                Some(existing[(at as i32 + step).rem_euclid(len) as usize])
            }
            Target::Special(_) => None,
        }
    }

    fn regular(&self, monitor: &str, number: u32) -> WorkspaceId {
        WorkspaceId::Regular(monitor.to_owned(), number)
    }

    /// The monitor a workspace belongs to (regular) or was last open on (special).
    fn monitor_of(&self, id: &WorkspaceId) -> MonitorName {
        match id {
            WorkspaceId::Regular(monitor, _) => monitor.clone(),
            WorkspaceId::Special(_) => self
                .spaces
                .get(id)
                .map_or_else(|| self.focused_or_first(), |s| s.monitor.clone()),
        }
    }

    /// The monitor a workspace is shown on (regular) or open on (special).
    fn monitor_showing(&self, id: &WorkspaceId) -> Option<MonitorName> {
        match id {
            WorkspaceId::Regular(monitor, n) => {
                (self.shown.get(monitor) == Some(n)).then(|| monitor.clone())
            }
            WorkspaceId::Special(name) => self
                .special_open
                .iter()
                .find(|(_, open)| *open == name)
                .map(|(m, _)| m.clone()),
        }
    }

    /// The workspace a new window on this monitor joins: the open special one, if any.
    fn visible_on(&self, monitor: &str) -> WorkspaceId {
        match self.special_open.get(monitor) {
            Some(name) => WorkspaceId::Special(name.clone()),
            None => self.regular(monitor, self.shown.get(monitor).copied().unwrap_or(1)),
        }
    }

    fn focused_or_first(&self) -> MonitorName {
        if self.monitors.contains(&self.focused_monitor) {
            self.focused_monitor.clone()
        } else {
            self.monitors.first().cloned().unwrap_or_default()
        }
    }

    fn known_monitor(&self, monitor: &str) -> MonitorName {
        if self.monitors.iter().any(|m| m == monitor) {
            monitor.to_owned()
        } else {
            self.focused_or_first()
        }
    }

    fn space_or_create(&mut self, id: WorkspaceId) -> &mut Workspace {
        let monitor = match &id {
            WorkspaceId::Regular(monitor, _) => monitor.clone(),
            WorkspaceId::Special(_) => self.focused_or_first(),
        };
        self.spaces.entry(id).or_insert_with(|| Workspace {
            monitor,
            ..Workspace::default()
        })
    }

    /// Drops the workspaces that are empty, not shown and not persistent.
    fn cleanup(&mut self) {
        let keep: Vec<bool> = self
            .spaces
            .iter()
            .map(|(id, space)| {
                !space.windows.is_empty()
                    || self.monitor_showing(id).is_some()
                    || matches!(id, WorkspaceId::Regular(m, n)
                        if self.rules.iter().any(|r| r.keeps(m, *n)))
            })
            .collect();
        let mut keep = keep.into_iter();
        self.spaces.retain(|_, _| keep.next().unwrap_or(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "A";
    const B: &str = "B";
    const W1: WindowId = WindowId(1);
    const W2: WindowId = WindowId(2);
    const W3: WindowId = WindowId(3);

    fn two_monitors() -> Workspaces {
        let mut ws = Workspaces::new(false);
        let effects = ws.set_monitors(vec![A.into(), B.into()], Vec::new());
        assert!(effects.is_empty(), "{effects:?}");
        ws
    }

    fn show(w: WindowId, m: &str) -> Effect {
        Effect::Show(w, m.into())
    }

    /// (monitor, number, shown, focused) of every workspace.
    fn spaces(ws: &Workspaces) -> Vec<(String, u32, bool, bool)> {
        ws.info()
            .into_iter()
            .map(|i| (i.monitor, i.number, i.shown, i.focused))
            .collect()
    }

    fn space(m: &str, n: u32, shown: bool, focused: bool) -> (String, u32, bool, bool) {
        (m.into(), n, shown, focused)
    }

    #[test]
    fn every_monitor_starts_on_its_own_one() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, B);
        ws.focus(W1);
        assert_eq!(
            spaces(&ws),
            [space(A, 1, true, true), space(B, 1, true, false)]
        );
    }

    #[test]
    fn switching_hides_the_old_workspace_and_shows_the_new_one() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.focus(W1);
        assert_eq!(
            ws.workspace(Target::Number(3)),
            [Effect::Hide(W1), Effect::FocusMonitor(A.into())]
        );
        // 1 still holds a window: kept, hidden.
        assert_eq!(
            spaces(&ws),
            [
                space(A, 1, false, false),
                space(A, 3, true, true),
                space(B, 1, true, false)
            ]
        );
        assert_eq!(
            ws.workspace(Target::Number(1)),
            [show(W1, A), Effect::Focus(W1)]
        );
        // 3 was empty: gone.
        assert_eq!(
            spaces(&ws),
            [space(A, 1, true, true), space(B, 1, true, false)]
        );
    }

    #[test]
    fn a_number_only_changes_the_focused_monitor() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, B);
        ws.focus(W2);
        ws.workspace(Target::Number(2));
        ws.focus_monitor(A);
        // B's 2 stays on B; A gets a 2 of its own.
        assert_eq!(
            ws.workspace(Target::Number(2)),
            [Effect::Hide(W1), Effect::FocusMonitor(A.into())]
        );
        assert_eq!(
            spaces(&ws),
            [
                space(A, 1, false, false),
                space(A, 2, true, true),
                space(B, 1, false, false),
                space(B, 2, true, false)
            ]
        );
    }

    #[test]
    fn a_click_in_another_monitors_bar_switches_that_monitor() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, B);
        ws.focus(W1);
        assert_eq!(
            ws.workspace_on(B, Target::Number(1)),
            [Effect::Focus(W2)],
            "its shown workspace: only the focus moves"
        );
        ws.focus(W1);
        assert_eq!(
            ws.workspace_on(B, Target::Number(4)),
            [Effect::Hide(W2), Effect::FocusMonitor(B.into())]
        );
        assert_eq!(spaces(&ws)[0], space(A, 1, true, false));
    }

    #[test]
    fn previous_and_back_and_forth_are_per_monitor() {
        let mut ws = Workspaces::new(true);
        ws.set_monitors(vec![A.into(), B.into()], Vec::new());
        ws.add_window(W1, A);
        ws.focus(W1);
        ws.workspace(Target::Number(4));
        assert_eq!(
            ws.workspace(Target::Number(4)),
            [show(W1, A), Effect::Focus(W1)],
            "pressing the current one goes back"
        );
        ws.workspace(Target::Number(4));
        ws.focus_monitor(B);
        assert!(
            ws.workspace(Target::Previous).is_empty(),
            "B has no previous"
        );
        ws.focus_monitor(A);
        assert_eq!(ws.workspace(Target::Previous)[0], show(W1, A));
    }

    #[test]
    fn relative_steps_through_the_monitors_workspaces_and_wraps() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, A);
        ws.add_window(W3, B);
        ws.focus(W3);
        ws.workspace(Target::Number(3));
        ws.focus(W2);
        ws.move_to_workspace(Target::Number(5), false);
        ws.workspace(Target::Relative(1));
        assert_eq!(spaces(&ws)[1], space(A, 5, true, true), "B's 3 is skipped");
        ws.workspace(Target::Relative(1));
        assert_eq!(spaces(&ws)[0], space(A, 1, true, true));
    }

    #[test]
    fn moving_a_window_silently_hides_it_and_focuses_what_is_left() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, A);
        ws.focus(W2);
        assert_eq!(
            ws.move_to_workspace(Target::Number(3), false),
            [Effect::Hide(W2), Effect::Focus(W1)]
        );
        assert_eq!(spaces(&ws)[1], space(A, 3, false, false));
    }

    #[test]
    fn moving_a_window_and_following_it() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, A);
        ws.focus(W2);
        assert_eq!(
            ws.move_to_workspace(Target::Number(3), true),
            [Effect::Hide(W1), show(W2, A), Effect::Focus(W2)]
        );
    }

    #[test]
    fn a_window_moved_to_a_number_stays_on_its_monitor() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, B);
        ws.focus(W2);
        ws.workspace(Target::Number(2));
        ws.focus(W1);
        // B shows a 2, but W1 goes to A's 2.
        assert_eq!(
            ws.move_to_workspace(Target::Number(2), false),
            [Effect::Hide(W1), Effect::FocusMonitor(A.into())]
        );
        assert_eq!(spaces(&ws)[0], space(A, 1, true, true));
        assert_eq!(spaces(&ws)[1], space(A, 2, false, false));
    }

    #[test]
    fn persistent_rules_apply_to_their_monitor_or_all() {
        let mut ws = Workspaces::new(false);
        let rules = vec![
            Rule {
                workspace: 7,
                monitor: None,
                persistent: true,
            },
            Rule {
                workspace: 3,
                monitor: Some(B.into()),
                persistent: true,
            },
        ];
        ws.set_monitors(vec![A.into(), B.into()], rules);
        assert_eq!(
            spaces(&ws),
            [
                space(A, 1, true, true),
                space(A, 7, false, false),
                space(B, 1, true, false),
                space(B, 3, false, false),
                space(B, 7, false, false)
            ]
        );
    }

    #[test]
    fn the_special_workspace_toggles_on_top() {
        let mut ws = Workspaces::new(false);
        ws.set_monitors(vec![A.into()], Vec::new());
        ws.add_window(W1, A);
        ws.add_window(W2, A);
        ws.focus(W2);
        ws.move_to_workspace(Target::Special(String::new()), false);
        assert_eq!(
            ws.toggle_special(""),
            [show(W2, A), Effect::Topmost(W2, true), Effect::Focus(W2)]
        );
        // A new window opened meanwhile joins the open special workspace.
        ws.add_window(W3, A);
        assert_eq!(
            ws.toggle_special(""),
            [
                Effect::Topmost(W2, false),
                Effect::Hide(W2),
                Effect::Topmost(W3, false),
                Effect::Hide(W3),
                Effect::Focus(W1)
            ]
        );
    }

    #[test]
    fn a_window_leaves_the_special_workspace_for_its_monitors_number() {
        let mut ws = two_monitors();
        ws.add_window(W1, B);
        ws.focus(W1);
        ws.move_to_workspace(Target::Special(String::new()), true);
        assert_eq!(
            ws.move_to_workspace(Target::Number(1), true),
            [Effect::Topmost(W1, false), show(W1, B), Effect::Focus(W1)]
        );
        assert_eq!(spaces(&ws)[1], space(B, 1, true, true));
    }

    #[test]
    fn dragging_a_window_to_the_other_monitor_changes_its_workspace() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.focus(W1);
        ws.window_on_monitor(W1, B);
        assert_eq!(
            spaces(&ws),
            [space(A, 1, true, false), space(B, 1, true, true)]
        );
        ws.focus_monitor(A);
        // W1 now belongs to B's 1: switching A does not hide it.
        assert_eq!(
            ws.workspace(Target::Number(3)),
            [Effect::FocusMonitor(A.into())]
        );
    }

    #[test]
    fn a_hidden_window_that_flashes_marks_its_workspace() {
        let mut ws = Workspaces::new(false);
        ws.set_monitors(vec![A.into()], Vec::new());
        ws.add_window(W1, A);
        ws.focus(W1);
        ws.move_to_workspace(Target::Number(2), false);
        ws.flash(W1);
        assert!(ws.info()[1].urgent);
        ws.workspace(Target::Number(2));
        // 1 was left empty: gone, 2 comes first.
        assert_eq!(ws.info()[0].number, 2);
        assert!(!ws.info()[0].urgent);
    }

    #[test]
    fn an_unplugged_monitor_hands_its_workspaces_over() {
        let mut ws = two_monitors();
        ws.add_window(W1, A);
        ws.add_window(W2, B);
        ws.add_window(W3, B);
        ws.focus(W3);
        ws.move_to_workspace(Target::Number(2), false);
        // B's 1 joins A's 1, which is shown; B's 2 joins A's 2, hidden.
        assert_eq!(ws.set_monitors(vec![A.into()], Vec::new()), [show(W2, A)]);
        assert_eq!(
            spaces(&ws),
            [space(A, 1, true, true), space(A, 2, false, false)]
        );
        // Plugged back in: it starts on an empty 1.
        assert!(
            ws.set_monitors(vec![A.into(), B.into()], Vec::new())
                .is_empty()
        );
        assert_eq!(spaces(&ws)[2], space(B, 1, true, false));
    }

    #[test]
    fn removed_windows_empty_their_workspace() {
        let mut ws = Workspaces::new(false);
        ws.set_monitors(vec![A.into()], Vec::new());
        ws.add_window(W1, A);
        ws.focus(W1);
        ws.move_to_workspace(Target::Number(2), false);
        ws.remove_window(W1);
        assert_eq!(spaces(&ws), [space(A, 1, true, true)]);
    }
}
