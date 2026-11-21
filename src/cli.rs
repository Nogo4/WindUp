use std::path::PathBuf;

use anyhow::{Context, bail};

/// Reads `--config <path>` from the command line arguments (without the program name).
pub fn config_path(args: impl IntoIterator<Item = String>) -> anyhow::Result<Option<PathBuf>> {
    let mut args = args.into_iter();
    let mut path = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => path = Some(PathBuf::from(args.next().context("--config needs a path")?)),
            other => bail!("unknown argument `{other}` (usage: windup [--config <path>])"),
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_config_path() {
        assert_eq!(config_path(args(&[])).unwrap(), None);
        assert_eq!(
            config_path(args(&["--config", "a.toml"])).unwrap(),
            Some(PathBuf::from("a.toml"))
        );
    }

    #[test]
    fn rejects_missing_path_and_unknown_arguments() {
        assert!(config_path(args(&["--config"])).is_err());
        assert!(config_path(args(&["--verbose"])).is_err());
    }
}
