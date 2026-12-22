//! The windows WindUp changed (hidden, kept on top), written down so that a WindUp that was
//! killed or crashed puts them back at its next start. A clean stop puts them back itself.
//!
//! One line per window: `hidden <handle> <process id>` or `topmost <handle> <process id>`. The
//! process id guards against a handle reused by another window since.

use std::path::PathBuf;

use crate::model::WindowId;

use super::window;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Hidden,
    Topmost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub change: Change,
    pub window: WindowId,
    pub process: u32,
}

/// `%LOCALAPPDATA%\windup\recovery.txt`: state, not settings, so not next to the config.
pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("windup").join("recovery.txt"))
}

/// Puts back what a previous WindUp left changed, then forgets it.
pub fn restore_previous() {
    let Some(path) = path() else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    for entry in parse(&text) {
        if !window::exists(entry.window) || window::process_id_of(entry.window) != entry.process {
            continue;
        }
        log::info!("putting back {:?} left by a previous WindUp", entry);
        match entry.change {
            Change::Hidden => window::show(entry.window),
            Change::Topmost => window::set_topmost(entry.window, false),
        }
    }
    let _ = std::fs::remove_file(&path);
}

/// The windows a previous WindUp left hidden, until `restore_previous` puts them back.
pub fn left_hidden() -> Vec<WindowId> {
    let text = path().and_then(|path| std::fs::read_to_string(path).ok());
    parse(&text.unwrap_or_default())
        .into_iter()
        .filter(|entry| entry.change == Change::Hidden)
        .filter(|entry| window::process_id_of(entry.window) == entry.process)
        .map(|entry| entry.window)
        .collect()
}

/// Replaces the file with the current list; removes it when the list is empty.
pub fn save(entries: &[Entry]) {
    let Some(path) = path() else {
        return;
    };
    let result = if entries.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, format(entries)))
    };
    if let Err(e) = result {
        log::error!("{}: {e}", path.display());
    }
}

fn format(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|entry| {
            let change = match entry.change {
                Change::Hidden => "hidden",
                Change::Topmost => "topmost",
            };
            format!("{change} {} {}\n", entry.window.0, entry.process)
        })
        .collect()
}

/// Lines it cannot read are skipped: a half-written file must not stop WindUp.
fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let change = match parts.next()? {
                "hidden" => Change::Hidden,
                "topmost" => Change::Topmost,
                _ => return None,
            };
            Some(Entry {
                change,
                window: WindowId(parts.next()?.parse().ok()?),
                process: parts.next()?.parse().ok()?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes_and_skips_garbage() {
        let entries = [
            Entry {
                change: Change::Hidden,
                window: WindowId(0x1234),
                process: 42,
            },
            Entry {
                change: Change::Topmost,
                window: WindowId(7),
                process: 8,
            },
        ];
        let text = format(&entries) + "hidden nope 3\nbanana\nhidden 5";
        assert_eq!(parse(&text), entries);
    }
}
