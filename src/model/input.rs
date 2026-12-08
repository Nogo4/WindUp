//! Keyboard and mouse values, as carried by events.

use std::fmt;

/// A key, by its Windows virtual-key code. Plain numbers so the model stays free of Win32.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(pub u16);

impl Key {
    pub const SHIFT_LEFT: Key = Key(0xA0);
    pub const SHIFT_RIGHT: Key = Key(0xA1);
    pub const CTRL_LEFT: Key = Key(0xA2);
    pub const CTRL_RIGHT: Key = Key(0xA3);
    pub const ALT_LEFT: Key = Key(0xA4);
    pub const ALT_RIGHT: Key = Key(0xA5);
    pub const WIN_LEFT: Key = Key(0x5B);
    pub const WIN_RIGHT: Key = Key(0x5C);
    /// Only the tests need it for now.
    #[cfg(test)]
    pub const TAB: Key = Key(0x09);
    pub const CAPS_LOCK: Key = Key(0x14);
    pub const NUM_LOCK: Key = Key(0x90);
    pub const SCROLL_LOCK: Key = Key(0x91);

    /// The key a name designates, in any case: the reverse of `name`, plus a few short forms.
    pub fn from_name(name: &str) -> Option<Key> {
        let alias = match name.to_ascii_lowercase().as_str() {
            "esc" => "Escape",
            "return" => "Enter",
            "pgup" => "PageUp",
            "pgdn" => "PageDown",
            "ins" => "Insert",
            "del" => "Delete",
            _ => name,
        };
        (0..=0xFF)
            .map(Key)
            .find(|key| key.name().is_some_and(|n| n.eq_ignore_ascii_case(alias)))
    }

    /// Ctrl, Alt, Shift or Win, either side.
    pub fn is_modifier(self) -> bool {
        matches!(self.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
    }

    /// A readable name for the keys that have one, for logs and later for the config.
    pub fn name(self) -> Option<String> {
        let name = match self.0 {
            0x30..=0x39 | 0x41..=0x5A => return Some(char::from(self.0 as u8).to_string()),
            0x70..=0x87 => return Some(format!("F{}", self.0 - 0x6F)),
            0x60..=0x69 => return Some(format!("Num{}", self.0 - 0x60)),
            0x08 => "Backspace",
            0x09 => "Tab",
            0x0D => "Enter",
            0x1B => "Escape",
            0x20 => "Space",
            0x21 => "PageUp",
            0x22 => "PageDown",
            0x23 => "End",
            0x24 => "Home",
            0x25 => "Left",
            0x26 => "Up",
            0x27 => "Right",
            0x28 => "Down",
            0x2C => "PrintScreen",
            0x2D => "Insert",
            0x2E => "Delete",
            0x14 => "CapsLock",
            0x90 => "NumLock",
            0x91 => "ScrollLock",
            0x5B => "LeftWin",
            0x5C => "RightWin",
            0x5D => "Menu",
            0xA0 => "LeftShift",
            0xA1 => "RightShift",
            0xA2 => "LeftCtrl",
            0xA3 => "RightCtrl",
            0xA4 => "LeftAlt",
            0xA5 => "RightAlt",
            0xAD => "VolumeMute",
            0xAE => "VolumeDown",
            0xAF => "VolumeUp",
            0xB0 => "MediaNext",
            0xB1 => "MediaPrevious",
            0xB3 => "MediaPlayPause",
            _ => return None,
        };
        Some(name.to_string())
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.name() {
            Some(name) => write!(f, "Key({name})"),
            None => write!(f, "Key({:#04x})", self.0),
        }
    }
}

/// Whether each modifier is held, either side counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// Whether each lock key is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LockKeys {
    pub caps: bool,
    pub num: bool,
    pub scroll: bool,
}

/// Screen coordinates in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    /// The side buttons, usually "back".
    X1,
    /// Usually "forward".
    X2,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys() {
        assert_eq!(Key(0x41).name().as_deref(), Some("A"));
        assert_eq!(Key(0x37).name().as_deref(), Some("7"));
        assert_eq!(Key(0x7B).name().as_deref(), Some("F12"));
        assert_eq!(Key::WIN_LEFT.name().as_deref(), Some("LeftWin"));
        assert_eq!(Key(0xFF).name(), None);
    }

    #[test]
    fn finds_keys_by_name() {
        assert_eq!(Key::from_name("tab"), Some(Key::TAB));
        assert_eq!(Key::from_name("f12"), Some(Key(0x7B)));
        assert_eq!(Key::from_name("q"), Some(Key(0x51)));
        assert_eq!(Key::from_name("Esc"), Some(Key(0x1B)));
        assert_eq!(Key::from_name("nope"), None);
        // Every named key is found again by its name.
        for code in 0..=0xFFu16 {
            if let Some(name) = Key(code).name() {
                assert_eq!(Key::from_name(&name), Some(Key(code)), "{name}");
            }
        }
    }
}
