use std::path::PathBuf;

use anyhow::{Context, bail};

const USAGE: &str = "usage: windup [--config <path>] [--watch-events] [--stop]";

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub config: Option<PathBuf>,
    /// Start every source and log each event, whether or not a component uses it.
    pub watch_events: bool,
    /// Stop the WindUp that is running, instead of starting one.
    pub stop: bool,
}

/// Reads the command line arguments (without the program name).
pub fn parse(args: impl IntoIterator<Item = String>) -> anyhow::Result<Args> {
    let mut args = args.into_iter();
    let mut parsed = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => {
                parsed.config = Some(PathBuf::from(args.next().context("--config needs a path")?))
            }
            "--watch-events" => parsed.watch_events = true,
            "--stop" => parsed.stop = true,
            other => bail!("unknown argument `{other}` ({USAGE})"),
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_arguments() {
        assert_eq!(parse(args(&[])).unwrap(), Args::default());
        assert_eq!(
            parse(args(&["--watch-events", "--config", "a.toml"])).unwrap(),
            Args {
                config: Some(PathBuf::from("a.toml")),
                watch_events: true,
                stop: false,
            }
        );
        assert!(parse(args(&["--stop"])).unwrap().stop);
    }

    #[test]
    fn rejects_missing_path_and_unknown_arguments() {
        assert!(parse(args(&["--config"])).is_err());
        assert!(parse(args(&["--verbose"])).is_err());
    }
}
