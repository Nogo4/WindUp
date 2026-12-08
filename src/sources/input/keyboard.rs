//! Turns raw key presses into events. Pure: the hook only feeds it codes.

use std::collections::HashSet;

use crate::model::{Event, Key, LockKeys, Modifiers};

/// What the hook does with a key, once `Keyboard::key` has taken it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Handed on to Windows untouched.
    Pass,
    /// Never reaches Windows or any application.
    Swallow {
        /// Windows opens the Start menu when Win is released with no other key pressed in between,
        /// and the swallowed key does not count: the hook has to inject one that does.
        cancel_start: bool,
    },
}

pub struct Keyboard {
    held: HashSet<Key>,
    modifiers: Modifiers,
    locks: LockKeys,
    /// Win+Tab opens the Task View: swallowed when set.
    block_task_view: bool,
    /// The Tab presses swallowed and not yet released: their release is swallowed too, and so is
    /// their auto-repeat.
    swallowed: bool,
    start_cancelled: bool,
}

impl Keyboard {
    /// `locks` is the state when the hook starts: afterwards, each press of a lock key toggles
    /// it. Asking Windows on each press does not work from a low-level hook, which runs before
    /// the toggle is applied.
    pub fn new(locks: LockKeys, block_task_view: bool) -> Self {
        Self {
            held: HashSet::new(),
            modifiers: Modifiers::default(),
            locks,
            block_task_view,
            swallowed: false,
            start_cancelled: false,
        }
    }

    /// To call after `key`, which updates the modifiers.
    pub fn verdict(&mut self, key: Key, down: bool) -> Verdict {
        if !self.block_task_view || key != Key::TAB {
            return Verdict::Pass;
        }
        if !down {
            // A Tab pressed before Win, or with Win already released, was not swallowed.
            return if std::mem::take(&mut self.swallowed) {
                Verdict::Swallow {
                    cancel_start: false,
                }
            } else {
                Verdict::Pass
            };
        }
        if !self.swallowed && !self.modifiers.win {
            return Verdict::Pass;
        }
        self.swallowed = true;
        let cancel_start = !self.start_cancelled;
        self.start_cancelled = true;
        Verdict::Swallow { cancel_start }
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
        if !modifiers.win {
            self.start_cancelled = false;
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

    #[test]
    fn reports_a_press_once_while_held() {
        let mut keyboard = Keyboard::new(LockKeys::default(), false);
        assert_eq!(keyboard.key(A, true), [Event::KeyDown(A)]);
        assert_eq!(keyboard.key(A, true), []);
        assert_eq!(keyboard.key(A, false), [Event::KeyUp(A)]);
    }

    #[test]
    fn tracks_modifiers_from_either_side() {
        let mut keyboard = Keyboard::new(LockKeys::default(), false);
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
            false,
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

    const SWALLOW: Verdict = Verdict::Swallow {
        cancel_start: false,
    };
    const SWALLOW_AND_CANCEL: Verdict = Verdict::Swallow { cancel_start: true };

    #[test]
    fn swallows_win_tab_and_cancels_the_start_menu_once() {
        let mut keyboard = Keyboard::new(LockKeys::default(), true);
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
        let mut keyboard = Keyboard::new(LockKeys::default(), true);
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
        let mut keyboard = Keyboard::new(LockKeys::default(), true);
        let all = verdicts(
            &mut keyboard,
            &[(Key::TAB, true), (Key::WIN_LEFT, true), (Key::TAB, false)],
        );
        assert_eq!(all, [Verdict::Pass; 3]);
    }

    #[test]
    fn nothing_is_swallowed_unless_asked() {
        let mut keyboard = Keyboard::new(LockKeys::default(), false);
        let all = verdicts(&mut keyboard, &[(Key::WIN_LEFT, true), (Key::TAB, true)]);
        assert_eq!(all, [Verdict::Pass; 2]);
    }
}
