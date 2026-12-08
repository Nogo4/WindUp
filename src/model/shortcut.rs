//! A keyboard shortcut: some modifiers and one key, like `Win+Tab`.

use std::fmt;
use std::str::FromStr;

use super::{Key, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl FromStr for Shortcut {
    type Err = String;

    /// `Ctrl`, `Alt`, `Shift` and `Win` (or `Super`) then one key, joined by `+`, in any case and
    /// any order: `Win+Tab`, `ctrl+shift+Escape`, `Alt+F4`.
    fn from_str(text: &str) -> Result<Self, String> {
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => Some(&mut modifiers.ctrl),
                "alt" => Some(&mut modifiers.alt),
                "shift" => Some(&mut modifiers.shift),
                "win" | "super" | "meta" => Some(&mut modifiers.win),
                _ => None,
            };
            if let Some(modifier) = modifier {
                if std::mem::replace(modifier, true) {
                    return Err(format!("`{text}` has `{part}` twice"));
                }
                continue;
            }
            let found = Key::from_name(part).filter(|key| !key.is_modifier());
            let found = found.ok_or_else(|| format!("`{part}` in `{text}` is not a key"))?;
            if key.replace(found).is_some() {
                return Err(format!("`{text}` has more than one key"));
            }
        }
        let key = key.ok_or_else(|| format!("`{text}` has no key"))?;
        // Without a modifier, disabling it would take the key away from every application.
        if modifiers == Modifiers::default() {
            return Err(format!(
                "`{text}` needs at least one of Ctrl, Alt, Shift or Win"
            ));
        }
        Ok(Self { modifiers, key })
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Modifiers {
            ctrl,
            alt,
            shift,
            win,
        } = self.modifiers;
        for (held, name) in [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (win, "Win")] {
            if held {
                write!(f, "{name}+")?;
            }
        }
        match self.key.name() {
            Some(name) => write!(f, "{name}"),
            None => write!(f, "{:#04x}", self.key.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Shortcut, String> {
        text.parse()
    }

    #[test]
    fn parses_modifiers_and_a_key_in_any_case_and_order() {
        let win_tab = Shortcut {
            modifiers: Modifiers {
                win: true,
                ..Modifiers::default()
            },
            key: Key::TAB,
        };
        assert_eq!(parse("Win+Tab"), Ok(win_tab));
        assert_eq!(parse(" super + tab "), Ok(win_tab));
        let all = parse("Tab+Shift+Alt+Ctrl+Win").unwrap();
        assert_eq!(
            all.modifiers,
            Modifiers {
                ctrl: true,
                alt: true,
                shift: true,
                win: true
            }
        );
        assert_eq!(parse("alt+f4").unwrap().key, Key(0x73));
        assert_eq!(parse("Ctrl+Shift+Esc").unwrap().key, Key(0x1B));
    }

    #[test]
    fn rejects_what_is_not_a_shortcut() {
        assert!(parse("").is_err());
        assert!(parse("Tab").unwrap_err().contains("at least one"));
        assert!(parse("Win").unwrap_err().contains("no key"));
        assert!(parse("Win+Banana").unwrap_err().contains("Banana"));
        assert!(parse("Win+Tab+Q").unwrap_err().contains("more than one"));
        assert!(parse("Win+Win+Tab").unwrap_err().contains("twice"));
        // A modifier key by its own name is not "the key" of a shortcut.
        assert!(parse("Win+LeftCtrl").is_err());
    }

    #[test]
    fn displays_in_a_canonical_form() {
        assert_eq!(parse("tab+win+ctrl").unwrap().to_string(), "Ctrl+Win+Tab");
        assert_eq!(parse("alt+f4").unwrap().to_string(), "Alt+F4");
    }
}
