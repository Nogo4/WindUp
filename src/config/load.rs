use std::path::Path;

use anyhow::Context;
use serde::de::{Deserialize, DeserializeOwned};
use toml::Spanned;
use toml::de::{DeTable, DeValue, Deserializer, ValueDeserializer};

use super::{Config, theme};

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
    let mut document = match DeTable::parse(text) {
        Ok(document) => document,
        // Not even valid TOML: nothing can be trusted.
        Err(e) => {
            return Loaded {
                config: Config::default(),
                errors: vec![e.to_string()],
            };
        }
    };
    let mut problems = Vec::new();
    theme::expand(document.get_mut(), &mut problems);
    let mut errors: Vec<String> = problems
        .into_iter()
        .map(|(problem, span)| format!("{}: {problem}", place(text, span.start)))
        .collect();
    let config = match Config::deserialize(Deserializer::from(document.clone())) {
        Ok(config) => config,
        Err(mut e) => {
            // Read from the document rather than the text, the error does not know the text.
            e.set_input(Some(text));
            errors.push(e.to_string());
            salvage(document.get_ref())
        }
    };
    Loaded { config, errors }
}

/// The same words as the errors of the TOML parser.
fn place(text: &str, offset: usize) -> String {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
    format!("line {line}, column {column}")
}

/// Reads each section by itself.
fn salvage(document: &DeTable) -> Config {
    Config {
        bar: section(document, "bar"),
        clock: section(document, "clock"),
        notifications: section(document, "notifications"),
        hide: section(document, "hide"),
        shortcuts: section(document, "shortcuts"),
        workspaces: section(document, "workspaces"),
        binds: entries(document, "binds"),
        widgets: entries(document, "widgets"),
        cards: entries(document, "cards"),
    }
}

fn read<T: DeserializeOwned>(value: &Spanned<DeValue>) -> Option<T> {
    T::deserialize(ValueDeserializer::from(value.clone())).ok()
}

/// The defaults if there is a mistake in it, `None` only if the section is not there.
fn section<T: DeserializeOwned + Default>(document: &DeTable, name: &str) -> Option<T> {
    document
        .get(name)
        .map(|value| read(value).unwrap_or_default())
}

/// Entry by entry: one with a mistake is left out, the others still work.
fn entries<T: DeserializeOwned>(document: &DeTable, name: &str) -> Vec<T> {
    document
        .get(name)
        .and_then(|value| value.get_ref().as_array())
        .map(|list| list.iter().filter_map(read).collect())
        .unwrap_or_default()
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
