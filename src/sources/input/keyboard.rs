//! Turns raw key presses into events. Pure: the hook only feeds it codes.

use std::collections::HashSet;

use crate::model::{Event, Key, LockKeys, Modifiers};

pub struct Keyboard {
    held: HashSet<Key>,
    modifiers: Modifiers,
    locks: LockKeys,
}

impl Keyboard {
    /// `locks` is the state when the hook starts: afterwards, each press of a lock key toggles
    /// it. Asking Windows on each press does not work from a low-level hook, which runs before
    /// the toggle is applied.
    pub fn new(locks: LockKeys) -> Self {
        Self {
            held: HashSet::new(),
            modifiers: Modifiers::default(),
            locks,
        }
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
        let mut keyboard = Keyboard::new(LockKeys::default());
        assert_eq!(keyboard.key(A, true), [Event::KeyDown(A)]);
        assert_eq!(keyboard.key(A, true), []);
        assert_eq!(keyboard.key(A, false), [Event::KeyUp(A)]);
    }

    #[test]
    fn tracks_modifiers_from_either_side() {
        let mut keyboard = Keyboard::new(LockKeys::default());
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
        let mut keyboard = Keyboard::new(LockKeys {
            num: true,
            ..LockKeys::default()
        });
        let events = keyboard.key(Key::NUM_LOCK, true);
        assert_eq!(events[1], Event::LockKeys(LockKeys::default()));
        assert_eq!(
            keyboard.key(Key::NUM_LOCK, false),
            [Event::KeyUp(Key::NUM_LOCK)]
        );
    }
}
