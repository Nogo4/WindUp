use std::path::PathBuf;

use anyhow::Context;

/// `%USERPROFILE%\.config\windup\windup.toml`, like `~/.config` on Linux.
pub fn default_path() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE").context("USERPROFILE is not set")?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("windup")
        .join("windup.toml"))
}
