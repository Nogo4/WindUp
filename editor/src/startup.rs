//! Starting WindUp when the user logs in, through the list Windows keeps in the registry.
//!
//! The list starts the editor with `--start`, not WindUp: a console program would open a terminal.

use std::path::{Path, PathBuf};

use anyhow::ensure;
use windows::core::HSTRING;
use windup::config;
use windup::platform::registry;

/// What Windows documents for a command of this list. It ignores longer ones without a word.
const MAX_COMMAND: usize = 260;

/// The entry of WindUp. `installer/windup.iss` removes it too.
pub struct Startup {
    run: HSTRING,
    /// Where Task Manager and the Settings note what the user turned off.
    approved: HSTRING,
    name: HSTRING,
}

impl Startup {
    pub fn new() -> Self {
        Self::under(r"Software\Microsoft\Windows\CurrentVersion")
    }

    fn under(key: &str) -> Self {
        Self {
            run: format!(r"{key}\Run").into(),
            approved: format!(r"{key}\Explorer\StartupApproved\Run").into(),
            name: "WindUp".into(),
        }
    }

    /// Whether WindUp will start: the entry is there, not turned off, and its program exists.
    pub fn is_on(&self) -> bool {
        registry::user_string(&self.run, &self.name)
            .and_then(|command| program(&command))
            .is_some_and(|program| program.is_file())
            && !registry::user_binary(&self.approved, &self.name).is_some_and(|v| turned_off(&v))
    }

    /// Starts WindUp with this config from the next login on.
    pub fn turn_on(&self, config: &Path) -> anyhow::Result<()> {
        // The usual file is found by itself.
        let config = (config::default_path()? != config).then_some(config);
        let command = command(&std::env::current_exe()?, config)?;
        registry::set_user_string(&self.run, &self.name, &command)?;
        // Turned off in Task Manager, it would stay so.
        registry::delete_user_value(&self.approved, &self.name)
    }

    pub fn turn_off(&self) -> anyhow::Result<()> {
        registry::delete_user_value(&self.run, &self.name)?;
        registry::delete_user_value(&self.approved, &self.name)
    }
}

fn command(editor: &Path, config: Option<&Path>) -> anyhow::Result<String> {
    let mut command = format!("\"{}\" --start", editor.display());
    if let Some(config) = config {
        command += &format!(" --config \"{}\"", config.display());
    }
    ensure!(
        command.encode_utf16().count() <= MAX_COMMAND,
        "the paths of the editor and of the config are too long for Windows to start WindUp"
    );
    Ok(command)
}

/// The program of a command made by `command`.
fn program(command: &str) -> Option<PathBuf> {
    let (program, _) = command.strip_prefix('"')?.split_once('"')?;
    Some(program.into())
}

/// Not documented: the first byte is odd for what is turned off, the rest is when it was.
fn turned_off(approved: &[u8]) -> bool {
    approved.first().is_some_and(|state| state % 2 == 1)
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};

    use super::*;

    #[test]
    fn the_command_starts_windup_with_its_config() {
        let editor = Path::new(r"C:\My apps\windup-editor.exe");
        let usual = command(editor, None).unwrap();
        assert_eq!(usual, r#""C:\My apps\windup-editor.exe" --start"#);
        assert_eq!(program(&usual).unwrap(), editor);
        assert_eq!(
            command(editor, Some(Path::new(r"D:\my theme.toml"))).unwrap(),
            r#""C:\My apps\windup-editor.exe" --start --config "D:\my theme.toml""#
        );
        assert!(command(editor, Some(Path::new(&"a".repeat(260)))).is_err());
    }

    #[test]
    fn knows_what_task_manager_turned_off() {
        assert!(turned_off(&[3, 0, 0, 0, 0xbf, 0xa1]));
        assert!(!turned_off(&[2, 0, 0, 0, 0, 0]));
        assert!(!turned_off(&[6, 0, 0, 0]));
        assert!(!turned_off(&[]));
    }

    /// In a key of its own: the real list must not change.
    #[test]
    fn turns_on_and_off() {
        let key = format!(r"Software\WindUp.Test.{}", std::process::id());
        let startup = Startup::under(&key);
        assert!(!startup.is_on());
        startup.turn_off().unwrap();
        startup.turn_on(Path::new(r"D:\a.toml")).unwrap();
        assert!(startup.is_on());
        let command = registry::user_string(&startup.run, &startup.name).unwrap();
        assert!(command.ends_with(r#" --start --config "D:\a.toml""#));
        startup.turn_off().unwrap();
        assert!(!startup.is_on());
        // Its program is gone.
        registry::set_user_string(&startup.run, &startup.name, r#""C:\no\such.exe" --start"#)
            .unwrap();
        assert!(!startup.is_on());
        let key = HSTRING::from(key);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &key) }
            .ok()
            .unwrap();
    }
}
