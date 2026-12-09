//! The pinned applications: WindUp's own list, kept in a file, first filled from the Windows
//! taskbar. Pure: reading the file and the registry happens elsewhere.

use serde::{Deserialize, Serialize};

use crate::model::AppId;

/// A pinned application as stored in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    /// What is opened to start it: a shortcut, a program or `shell:AppsFolder\<AUMID>`.
    pub launch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

impl Entry {
    pub fn app(&self) -> AppId {
        AppId {
            aumid: self.aumid.clone(),
            exe: self.exe.clone(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    pin: Vec<Entry>,
}

const HEADER: &str = "# Applications épinglées à la barre WindUp, dans l'ordre.\n\
# Écrit par WindUp à chaque épinglage, désépinglage ou déplacement : modifiable à la main\n\
# quand WindUp ne tourne pas.\n\n";

pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    toml::from_str::<File>(text)
        .map(|file| file.pin)
        .map_err(|e| e.to_string())
}

pub fn write(entries: &[Entry]) -> String {
    let file = File {
        pin: entries.to_vec(),
    };
    let body = toml::to_string(&file).unwrap_or_default();
    format!("{HEADER}{body}")
}

/// The item ID lists stored in the `Favorites` value of the Taskband registry key, in the
/// order of the taskbar. The format is undocumented but stable since Windows 7: each entry is a
/// zero byte, the list's length as a little-endian `u32`, then the list. A last byte (0xFF)
/// ends it. Anything that does not fit stops the reading: what was read so far is kept.
pub fn favorites(blob: &[u8]) -> Vec<&[u8]> {
    let mut entries = Vec::new();
    let mut rest = blob;
    while let [0, a, b, c, d, tail @ ..] = rest {
        let size = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        if size == 0 || size > tail.len() {
            break;
        }
        entries.push(&tail[..size]);
        rest = &tail[size..];
    }
    entries
}

/// Moves an item to another place, the others shifting to make room.
pub fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from >= list.len() {
        return;
    }
    let item = list.remove(from);
    list.insert(to.min(list.len()), item);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        Entry {
            name: name.into(),
            launch: format!(r"C:\{name}.lnk"),
            aumid: None,
            exe: Some(format!(r"C:\{name}.exe")),
        }
    }

    #[test]
    fn file_round_trips() {
        let mut store = entry("Store");
        store.aumid = Some("Microsoft.WindowsStore_8wekyb3d8bbwe!App".into());
        store.exe = None;
        let entries = vec![entry("Chrome"), store];
        assert_eq!(parse(&write(&entries)).unwrap(), entries);
        assert_eq!(parse("").unwrap(), []);
        assert!(parse("[[pin]]\nname = \"x\"").is_err());
    }

    #[test]
    fn splits_the_favorites_value() {
        let blob = [0, 2, 0, 0, 0, 0xa, 0xb, 0, 1, 0, 0, 0, 0xc, 0xff];
        assert_eq!(favorites(&blob), [&[0xa, 0xb][..], &[0xc][..]]);
        // Cut short: what was read is kept.
        assert_eq!(favorites(&blob[..9]), [&[0xa, 0xb][..]]);
        assert!(favorites(&[]).is_empty());
    }

    #[test]
    fn moves_items() {
        let mut list = vec![1, 2, 3, 4];
        move_item(&mut list, 0, 2);
        assert_eq!(list, [2, 3, 1, 4]);
        move_item(&mut list, 3, 0);
        assert_eq!(list, [4, 2, 3, 1]);
        move_item(&mut list, 1, 10);
        assert_eq!(list, [4, 3, 1, 2]);
        move_item(&mut list, 9, 0);
        assert_eq!(list, [4, 3, 1, 2]);
    }
}
