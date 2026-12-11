use std::path::Path;

use anyhow::Context;

use super::Config;

/// The parsed config plus the problems found on the way, already worded for the log.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub errors: Vec<String>,
}

/// Reads and parses the file. A missing file is not an error: it simply means an empty desktop.
pub fn load(path: &Path) -> anyhow::Result<Option<Loaded>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(parse(&text))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Parses the file, salvaging what can be: a section with a bad value still exists, with its
/// default values, so a typo does not make a component vanish.
pub fn parse(text: &str) -> Loaded {
    let error = match toml::from_str::<Config>(text) {
        Ok(config) => {
            return Loaded {
                config,
                errors: Vec::new(),
            };
        }
        Err(e) => e.to_string(),
    };
    let config = match toml::from_str::<toml::Table>(text) {
        Ok(table) => Config {
            bar: table
                .get("bar")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            clock: table
                .get("clock")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            notifications: table
                .get("notifications")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            hide: table
                .get("hide")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            shortcuts: table
                .get("shortcuts")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            workspaces: table
                .get("workspaces")
                .map(|v| v.clone().try_into().unwrap_or_default()),
            // Bind by bind: one with a mistake is left out, the others still work.
            binds: table
                .get("binds")
                .and_then(toml::Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|bind| bind.clone().try_into().ok())
                        .collect()
                })
                .unwrap_or_default(),
            // Same for widgets: a mistake in one leaves the others on screen.
            widgets: table
                .get("widgets")
                .and_then(toml::Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|widget| widget.clone().try_into().ok())
                        .collect()
                })
                .unwrap_or_default(),
        },
        // Not even valid TOML: nothing can be trusted.
        Err(_) => Config::default(),
    };
    Loaded {
        config,
        errors: vec![error],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ClockConfig;

    /// Checks the config on this machine: run by hand with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn loads_the_user_config() {
        let path = crate::config::default_path().unwrap();
        let loaded = load(&path).unwrap().expect("no config");
        assert!(loaded.errors.is_empty(), "{:#?}", loaded.errors);
        println!("{:#?}", loaded.config.bar);
    }

    #[test]
    fn empty_file_has_no_component() {
        assert_eq!(parse("").config, Config::default());
        assert!(parse("").config.clock.is_none());
    }

    #[test]
    fn bad_value_is_reported_with_its_line_and_section_falls_back_to_defaults() {
        let loaded = parse("[clock]\nheight = 40\nbackground = \"red\"\n");
        assert_eq!(loaded.config.clock, Some(ClockConfig::default()));
        assert_eq!(loaded.errors.len(), 1);
        assert!(loaded.errors[0].contains("line 3"), "{}", loaded.errors[0]);
        assert!(loaded.errors[0].contains("red"), "{}", loaded.errors[0]);
    }

    #[test]
    fn typos_are_rejected() {
        let loaded = parse("[clock]\nbackgroud = \"#000000\"\n");
        assert!(
            loaded.errors[0].contains("backgroud"),
            "{}",
            loaded.errors[0]
        );
        let loaded = parse("[clok]\n");
        assert!(loaded.errors[0].contains("clok"), "{}", loaded.errors[0]);
        assert!(loaded.config.clock.is_none());
    }

    #[test]
    fn invalid_toml_gives_nothing() {
        let loaded = parse("[clock\n");
        assert!(loaded.config.clock.is_none());
        assert_eq!(loaded.errors.len(), 1);
    }
}
