use std::path::Path;

use anyhow::Context;
use serde::de::{Deserialize, DeserializeOwned};
use toml::Spanned;
use toml::de::{DeTable, DeValue, Deserializer, ValueDeserializer};

use super::bar::BarOverride;
use super::{BarConfig, CardConfig, Config, WidgetConfig, theme};

/// The parsed config plus the problems found on the way, already worded for the log.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub errors: Vec<String>,
    /// Which entry of the file each of `config.widgets` and `config.cards` is, from 0: the
    /// entries with a mistake are left out.
    pub widgets: Vec<usize>,
    pub cards: Vec<usize>,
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
                widgets: Vec::new(),
                cards: Vec::new(),
            };
        }
    };
    let mut problems = Vec::new();
    theme::expand(document.get_mut(), &mut problems);
    let overrides = take_overrides(document.get_mut(), &mut problems);
    let mut errors: Vec<String> = problems
        .into_iter()
        .map(|(problem, span)| format!("{}: {problem}", place(text, span.start)))
        .collect();
    let mut config = match Config::deserialize(Deserializer::from(document.clone())) {
        Ok(config) => config,
        Err(mut e) => {
            // Read from the document rather than the text, the error does not know the text.
            e.set_input(Some(text));
            errors.push(e.to_string());
            salvage(document.get_ref())
        }
    };
    if let Some(bar) = &mut config.bar {
        for entry in overrides {
            match bar_override(entry) {
                Ok(entry) => bar.overrides.push(entry),
                // Left out: its monitors get the bar of `[bar]`.
                Err(mut e) => {
                    e.set_input(Some(text));
                    let error = e.to_string();
                    // A mistake in `[bar]` is found again in each of its overrides.
                    if !errors.contains(&error) {
                        errors.push(error);
                    }
                }
            }
        }
    }
    let widgets = kept::<WidgetConfig>(document.get_ref(), "widgets", config.widgets.len());
    let cards = kept::<CardConfig>(document.get_ref(), "cards", config.cards.len());
    Loaded {
        config,
        errors,
        widgets,
        cards,
    }
}

/// The file with its `[vars]` and `[styles]` put where they are used, whatever the mistakes in
/// it. `None` if it is not valid TOML.
pub fn resolved(text: &str) -> Option<toml::Table> {
    let mut document = DeTable::parse(text).ok()?;
    theme::expand(document.get_mut(), &mut Vec::new());
    toml::Table::deserialize(Deserializer::from(document)).ok()
}

/// Takes the `[[bar.override]]` entries out of `[bar]`, each completed with the keys of `[bar]`
/// it leaves out, so that it is read, and its mistakes reported, as `[bar]` is.
fn take_overrides<'i>(
    document: &mut DeTable<'i>,
    problems: &mut Vec<theme::Problem>,
) -> Vec<DeTable<'i>> {
    let Some(bar) = document.get_mut("bar") else {
        return Vec::new();
    };
    let DeValue::Table(bar) = bar.get_mut() else {
        return Vec::new();
    };
    let Some(entries) = bar.remove("override") else {
        return Vec::new();
    };
    let span = entries.span();
    let DeValue::Array(entries) = entries.into_inner() else {
        problems.push(("write `[[bar.override]]`, with two brackets".into(), span));
        return Vec::new();
    };
    // The monitors of `[bar]` are not a default for those of an override.
    let mut base = bar.clone();
    base.remove("monitors");
    let mut tables = Vec::new();
    for entry in entries {
        let span = entry.span();
        match entry.into_inner() {
            DeValue::Table(table) if !table.contains_key("monitors") => problems.push((
                "`[[bar.override]]` needs `monitors`, e.g. \"others\"".into(),
                span,
            )),
            DeValue::Table(mut table) => {
                theme::merge(&mut table, base.clone());
                tables.push(table);
            }
            _ => problems.push(("`[[bar.override]]` must be a table".into(), span)),
        }
    }
    tables
}

fn bar_override(table: DeTable) -> Result<BarOverride, toml::de::Error> {
    let bar = BarConfig::deserialize(Deserializer::from(Spanned::new(0..0, table)))?;
    Ok(BarOverride {
        // They say which bar a monitor gets, not whether it gets one: `on` reads them here.
        monitors: bar.monitors.clone(),
        bar,
    })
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
        launcher: section(document, "launcher"),
        hide: section(document, "hide"),
        shortcuts: section(document, "shortcuts"),
        workspaces: section(document, "workspaces"),
        windows: section(document, "windows"),
        binds: entries(document, "binds"),
        widgets: entries(document, "widgets"),
        cards: entries(document, "cards"),
        wallpapers: entries(document, "wallpapers"),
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

/// Which entries of the list `entries` kept, `count` being how many.
fn kept<T: DeserializeOwned>(document: &DeTable, name: &str, count: usize) -> Vec<usize> {
    let list = document
        .get(name)
        .and_then(|value| value.get_ref().as_array());
    match list {
        Some(list) if list.len() != count => (0..)
            .zip(list.iter())
            .filter_map(|(index, value)| read::<T>(value).map(|_| index))
            .collect(),
        _ => (0..count).collect(),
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
    fn the_entries_left_out_do_not_shift_the_numbers_of_the_others() {
        let loaded = parse("[[cards]]\n[[cards]]\nwidth = 0\n[[cards]]\n[[widgets]]\n");
        assert_eq!(loaded.config.cards.len(), 2);
        assert_eq!(loaded.cards, [0, 2]);
        assert_eq!(loaded.widgets, [0]);
    }

    #[test]
    fn a_resolved_file_has_its_variables_and_styles_in_place() {
        let table = resolved(
            "[vars]\nblue = \"#0000ff\"\n[styles.a]\nradius = 4\n\
             [clock]\nuse = \"a\"\nbackground = \"$blue\"\nheight = 0\n",
        )
        .unwrap();
        let clock = table["clock"].as_table().unwrap();
        assert_eq!(clock["background"].as_str(), Some("#0000ff"));
        assert_eq!(clock["radius"].as_integer(), Some(4));
        // A mistake for WindUp, but still a value to show.
        assert_eq!(clock["height"].as_integer(), Some(0));
        assert!(!table.contains_key("vars") && !clock.contains_key("use"));
        assert!(resolved("[clock").is_none());
    }

    #[test]
    fn invalid_toml_gives_nothing() {
        let loaded = parse("[clock\n");
        assert!(loaded.config.clock.is_none());
        assert_eq!(loaded.errors.len(), 1);
    }
}
