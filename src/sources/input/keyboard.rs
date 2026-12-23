//! Turns raw key presses into events. Pure: the hook only feeds it codes.

use std::collections::HashSet;

use crate::model::{Event, Key, LockKeys, Modifiers, Shortcut};

/// What the hook does with a key, once `Keyboard::key` has taken it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Handed on to Windows untouched.
    Pass,
    /// Never reaches Windows or any application.
    Swallow {
        /// Windows opens the Start menu when Win is released with no other key pressed in
        /// between (and focuses the menu bar for Alt), and the swallowed key does not count: the
        /// hook has to inject one that does.
        cancel_tap: bool,
    },
}

pub struct Keyboard {
    held: HashSet<Key>,
    modifiers: Modifiers,
    locks: LockKeys,
    /// The Windows shortcuts the user turned off: swallowed, so that WindUp can use them.
    disabled: Vec<Shortcut>,
    /// The shortcuts bound to WindUp actions: swallowed too, and reported.
    bound: Vec<Shortcut>,
    /// Those of `bound` that a held key does not fire again.
    once: Vec<Shortcut>,
    /// The bound shortcut the last `verdict` recognized, until `take_fired` reads it.
    fired: Option<Shortcut>,
    /// The keys swallowed and not yet released: their release is swallowed too, and so is their
    /// auto-repeat.
    swallowed: HashSet<Key>,
    /// Whether a key was already injected for the Win or Alt being held.
    tap_cancelled: bool,
}

impl Keyboard {
    /// `locks` is the state when the hook starts: afterwards, each press of a lock key toggles
    /// it. Asking Windows on each press does not work from a low-level hook, which runs before
    /// the toggle is applied.
    pub fn new(locks: LockKeys, disabled: Vec<Shortcut>) -> Self {
        Self {
            held: HashSet::new(),
            modifiers: Modifiers::default(),
            locks,
            disabled,
            bound: Vec::new(),
            once: Vec::new(),
            fired: None,
            swallowed: HashSet::new(),
            tap_cancelled: false,
        }
    }

    pub fn with_binds(mut self, bound: Vec<Shortcut>) -> Self {
        self.bound = bound;
        self
    }

    /// Binds that fire on the press only: repeated, one that opens and closes something would
    /// flicker for as long as it is held.
    pub fn with_binds_once(mut self, once: Vec<Shortcut>) -> Self {
        self.bound.extend(&once);
        self.once = once;
        self
    }

    /// The bound shortcut recognized by the last `verdict`, on its press and, unless it is one
    /// that fires once, on each repeat.
    pub fn take_fired(&mut self) -> Option<Shortcut> {
        self.fired.take()
    }

    /// To call after `key`, which updates the modifiers.
    pub fn verdict(&mut self, key: Key, down: bool) -> Verdict {
        const SWALLOW: Verdict = Verdict::Swallow { cancel_tap: false };
        if self.disabled.is_empty() && self.bound.is_empty() {
            return Verdict::Pass;
        }
        if !down {
            // A key pressed before its modifiers, or released after them, was not swallowed.
            return if self.swallowed.remove(&key) {
                SWALLOW
            } else {
                Verdict::Pass
            };
        }
        // Exactly these modifiers: turning off Win+Tab leaves Win+Shift+Tab alone.
        let pressed = Shortcut {
            modifiers: self.modifiers,
            key,
        };
        let bound = self.bound.contains(&pressed);
        // An auto-repeat: swallowed like the press, and a bind fires again.
        let repeat = self.swallowed.contains(&key);
        if bound && !(repeat && self.once.contains(&pressed)) {
            self.fired = Some(pressed);
        }
        if repeat {
            return SWALLOW;
        }
        if !bound && !self.disabled.contains(&pressed) {
            return Verdict::Pass;
        }
        self.swallowed.insert(key);
        let tap = (pressed.modifiers.win || pressed.modifiers.alt) && !self.tap_cancelled;
        self.tap_cancelled |= tap;
        Verdict::Swallow { cancel_tap: tap }
    }

    pub fn initial(&self) -> [Event; 2] {
        [
            Event::Modifiers(self.modifiers),
            Event::LockKeys(self.locks),
        ]
    }

    pub fn key(&mut self, key: Key, down: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if down {
            // Holding a key repeats the press: only the first one is news.
            if !self.held.insert(key) {
                return events;
            }
            events.push(Event::KeyDown(key));
            if self.toggle_lock(key) {
                events.push(Event::LockKeys(self.locks));
            }
        } else {
            // Also reported for keys held before WindUp started, which were never seen down.
            self.held.remove(&key);
            events.push(Event::KeyUp(key));
        }
        let modifiers = self.compute_modifiers();
        if !modifiers.win && !modifiers.alt {
            self.tap_cancelled = false;
        }
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            events.push(Event::Modifiers(modifiers));
        }
        events
    }

    fn toggle_lock(&mut self, key: Key) -> bool {
        let lock = match key {
            Key::CAPS_LOCK => &mut self.locks.caps,
            Key::NUM_LOCK => &mut self.locks.num,
            Key::SCROLL_LOCK => &mut self.locks.scroll,
            _ => return false,
        };
        *lock = !*lock;
        true
    }

    fn compute_modifiers(&self) -> Modifiers {
        let any = |keys: [Key; 2]| keys.iter().any(|key| self.held.contains(key));
        Modifiers {
            ctrl: any([Key::CTRL_LEFT, Key::CTRL_RIGHT]),
            alt: any([Key::ALT_LEFT, Key::ALT_RIGHT]),
            shift: any([Key::SHIFT_LEFT, Key::SHIFT_RIGHT]),
            win: any([Key::WIN_LEFT, Key::WIN_RIGHT]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Key = Key(0x41);

    fn shortcut(text: &str) -> Shortcut {
        text.parse().unwrap()
    }

    #[test]
    fn reports_a_press_once_while_held() {
        let mut keyboard = Keyboard::new(LockKeys::default(), Vec::new());
        assert_eq!(keyboard.key(A, true), [Event::KeyDown(A)]);
        assert_eq!(keyboard.key(A, true), []);
        assert_eq!(keyboard.key(A, false), [Event::KeyUp(A)]);
    }

    #[test]
    fn tracks_modifiers_from_either_side() {
        let mut keyboard = Keyboard::new(LockKeys::default(), Vec::new());
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        assert_eq!(
            keyboard.key(Key::CTRL_LEFT, true),
            [Event::KeyDown(Key::CTRL_LEFT), Event::Modifiers(ctrl)]
        );
        // Still held through the right one.
        assert_eq!(
            keyboard.key(Key::CTRL_RIGHT, true),
            [Event::KeyDown(Key::CTRL_RIGHT)]
        );
        assert_eq!(
            keyboard.key(Key::CTRL_LEFT, false),
            [Event::KeyUp(Key::CTRL_LEFT)]
        );
        assert_eq!(
            keyboard.key(Key::CTRL_RIGHT, false),
            [
                Event::KeyUp(Key::CTRL_RIGHT),
                Event::Modifiers(Modifiers::default())
            ]
        );
    }

    #[test]
    fn toggles_lock_keys_on_press() {
        let mut keyboard = Keyboard::new(
            LockKeys {
                num: true,
                ..LockKeys::default()
            },
            Vec::new(),
        );
        let events = keyboard.key(Key::NUM_LOCK, true);
        assert_eq!(events[1], Event::LockKeys(LockKeys::default()));
        assert_eq!(
            keyboard.key(Key::NUM_LOCK, false),
            [Event::KeyUp(Key::NUM_LOCK)]
        );
    }

    /// What the hook would do for each key, in order, as `(key, down)`.
    fn verdicts(keyboard: &mut Keyboard, keys: &[(Key, bool)]) -> Vec<Verdict> {
        keys.iter()
            .map(|&(key, down)| {
                keyboard.key(key, down);
                keyboard.verdict(key, down)
            })
            .collect()
    }

    const SWALLOW: Verdict = Verdict::Swallow { cancel_tap: false };
    const SWALLOW_AND_CANCEL: Verdict = Verdict::Swallow { cancel_tap: true };

    #[test]
    fn swallows_win_tab_and_cancels_the_start_menu_once() {
        let mut keyboard = Keyboard::new(LockKeys::default(), vec![shortcut("Win+Tab")]);
        let first = verdicts(
            &mut keyboard,
            &[
                (Key::WIN_LEFT, true),
                (Key::TAB, true),
                (Key::TAB, true), // auto-repeat
                (Key::TAB, false),
                (Key::TAB, true), // a second press with Win still held
                (Key::TAB, false),
                (Key::WIN_LEFT, false),
            ],
        );
        assert_eq!(
            first,
            [
                Verdict::Pass,
                SWALLOW_AND_CANCEL,
                SWALLOW,
                SWALLOW,
                SWALLOW,
                SWALLOW,
                Verdict::Pass
            ]
        );
        // Win released: the next Win+Tab cancels the Start menu again.
        let second = verdicts(&mut keyboard, &[(Key::WIN_LEFT, true), (Key::TAB, true)]);
        assert_eq!(second[1], SWALLOW_AND_CANCEL);
    }

    #[test]
    fn tab_without_win_passes() {
        let mut keyboard = Keyboard::new(LockKeys::default(), vec![shortcut("Win+Tab")]);
        let all = verdicts(
            &mut keyboard,
            &[
                (Key::ALT_LEFT, true),
                (Key::TAB, true),
                (Key::TAB, false),
                (Key::ALT_LEFT, false),
            ],
        );
        assert_eq!(all, [Verdict::Pass; 4]);
    }

    #[test]
    fn a_tab_held_before_win_is_not_swallowed() {
        let mut keyboard = Keyboard::new(LockKeys::default(), vec![shortcut("Win+Tab")]);
        let all = verdicts(
            &mut keyboard,
            &[(Key::TAB, true), (Key::WIN_LEFT, true), (Key::TAB, false)],
        );
        assert_eq!(all, [Verdict::Pass; 3]);
    }

    #[test]
    fn only_the_exact_modifiers_are_swallowed() {
        let mut keyboard = Keyboard::new(LockKeys::default(), vec![shortcut("Win+Tab")]);
        let all = verdicts(
            &mut keyboard,
            &[
                (Key::WIN_LEFT, true),
                (Key::SHIFT_LEFT, true),
                (Key::TAB, true),
                (Key::TAB, false),
            ],
        );
        assert_eq!(all, [Verdict::Pass; 4]);
    }

    #[test]
    fn handles_several_shortcuts_and_either_side_of_a_modifier() {
        let mut keyboard = Keyboard::new(
            LockKeys::default(),
            vec![shortcut("Win+Tab"), shortcut("Ctrl+Shift+Esc")],
        );
        let all = verdicts(
            &mut keyboard,
            &[
                (Key::CTRL_RIGHT, true),
                (Key::SHIFT_LEFT, true),
                (Key(0x1B), true),
                (Key(0x1B), false),
            ],
        );
        // No Win or Alt held: nothing to cancel.
        assert_eq!(all, [Verdict::Pass, Verdict::Pass, SWALLOW, SWALLOW]);
    }

    #[test]
    fn alt_shortcuts_cancel_the_menu_bar_focus() {
        let mut keyboard = Keyboard::new(LockKeys::default(), vec![shortcut("Alt+F4")]);
        let all = verdicts(&mut keyboard, &[(Key::ALT_LEFT, true), (Key(0x73), true)]);
        assert_eq!(all[1], SWALLOW_AND_CANCEL);
    }

    #[test]
    fn binds_are_swallowed_and_fire_on_each_press_and_repeat() {
        let bind = shortcut("Win+Alt+L");
        let mut keyboard = Keyboard::new(LockKeys::default(), Vec::new()).with_binds(vec![bind]);
        let l = Key(0x4C);
        let mut verdicts = Vec::new();
        let mut fired = Vec::new();
        for (key, down) in [
            (Key::WIN_LEFT, true),
            (Key::ALT_LEFT, true),
            (l, true),
            (l, true), // auto-repeat
            (l, false),
            (Key::ALT_LEFT, false),
            (l, true), // Win+L: not bound
        ] {
            keyboard.key(key, down);
            verdicts.push(keyboard.verdict(key, down));
            fired.push(keyboard.take_fired());
        }
        assert_eq!(
            verdicts,
            [
                Verdict::Pass,
                Verdict::Pass,
                SWALLOW_AND_CANCEL,
                SWALLOW,
                SWALLOW,
                Verdict::Pass,
                Verdict::Pass
            ]
        );
        assert_eq!(
            fired,
            [None, None, Some(bind), Some(bind), None, None, None]
        );
    }

    #[test]
    fn a_bind_that_fires_once_ignores_the_repeats() {
        let bind = shortcut("Win+A");
        let mut keyboard =
            Keyboard::new(LockKeys::default(), Vec::new()).with_binds_once(vec![bind]);
        let mut fired = Vec::new();
        for (key, down) in [
            (Key::WIN_LEFT, true),
            (A, true),
            (A, true), // auto-repeat
            (A, false),
            (A, true), // pressed again with Win still held
        ] {
            keyboard.key(key, down);
            let verdict = keyboard.verdict(key, down);
            assert_eq!(verdict == Verdict::Pass, key == Key::WIN_LEFT);
            fired.push(keyboard.take_fired());
        }
        assert_eq!(fired, [None, Some(bind), None, None, Some(bind)]);
    }

    #[test]
    fn nothing_is_swallowed_unless_asked() {
        let mut keyboard = Keyboard::new(LockKeys::default(), Vec::new());
        let all = verdicts(&mut keyboard, &[(Key::WIN_LEFT, true), (Key::TAB, true)]);
        assert_eq!(all, [Verdict::Pass; 2]);
    }
}
