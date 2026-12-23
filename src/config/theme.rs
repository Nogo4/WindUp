//! `[vars]` and `[styles]`: values and groups of keys written once and used anywhere.
//!
//! They are replaced in the parsed document before any section is read, so every key of every
//! section accepts them. Values keep their position in the file, so a mistake is still
//! reported where it was written.

use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// The key that brings in the keys of a style.
const USE: &str = "use";

/// What is wrong, and where in the file.
pub type Problem = (String, Range<usize>);

/// Removes `[vars]` and `[styles]` from the document and puts their content where it is used.
pub fn expand(document: &mut DeTable<'_>, problems: &mut Vec<Problem>) {
    let mut section = |name: &str| {
        let value = document.remove(name)?;
        let span = value.span();
        match value.into_inner() {
            DeValue::Table(table) => Some(table),
            _ => {
                problems.push((format!("`{name}` must be a table"), span));
                None
            }
        }
    };
    let vars = section("vars").unwrap_or_default();
    let styles = section("styles").unwrap_or_default();
    let mut theme = Theme {
        vars: &vars,
        styles: &styles,
        problems,
    };
    theme.table(document);
}

struct Theme<'a, 'i> {
    vars: &'a DeTable<'i>,
    styles: &'a DeTable<'i>,
    problems: &'a mut Vec<Problem>,
}

impl<'i> Theme<'_, 'i> {
    fn table(&mut self, table: &mut DeTable<'i>) {
        self.apply_styles(table, &mut Vec::new());
        for (_, value) in table.iter_mut() {
            self.value(value, &mut Vec::new());
        }
    }

    /// Replaces the variables in `value`. `open` holds the variables being replaced, to stop
    /// at one that ends up using itself.
    fn value(&mut self, value: &mut Spanned<DeValue<'i>>, open: &mut Vec<String>) {
        let span = value.span();
        let text = match value.get_mut() {
            DeValue::Table(table) => {
                self.apply_styles(table, &mut Vec::new());
                for (_, value) in table.iter_mut() {
                    self.value(value, open);
                }
                return;
            }
            DeValue::Array(array) => {
                for value in array.iter_mut() {
                    self.value(value, open);
                }
                return;
            }
            DeValue::String(text) => text,
            _ => return,
        };
        if let Some(escaped) = text.strip_prefix("$$") {
            *text = format!("${escaped}").into();
            return;
        }
        let Some((name, opacity)) = reference(text) else {
            return;
        };
        let (name, whole) = (name.to_string(), text.to_string());
        let Some(var) = self.vars.get(name.as_str()) else {
            self.problems
                .push((format!("unknown variable `${name}`"), span));
            return;
        };
        if open.contains(&name) {
            self.problems
                .push((format!("the variable `${name}` uses itself"), span));
            return;
        }
        let mut replacement = var.clone();
        open.push(name);
        self.value(&mut replacement, open);
        open.pop();
        if let Some(percent) = opacity {
            let Some(color) = replacement
                .get_ref()
                .as_str()
                .and_then(|hex| with_opacity(hex, percent))
            else {
                self.problems.push((
                    format!("`{whole}`: only a color can be given an opacity"),
                    span,
                ));
                return;
            };
            replacement = Spanned::new(span.clone(), DeValue::String(color.into()));
        }
        // Reported where it is used: the same value can be right for one key and wrong for
        // another.
        *value = Spanned::new(span, replacement.into_inner());
    }

    /// Adds the keys of the styles named by `use`, which is removed. The table's own keys win,
    /// then the last style named. `open` holds the styles being applied.
    fn apply_styles(&mut self, table: &mut DeTable<'i>, open: &mut Vec<String>) {
        let Some(used) = table.remove(USE) else {
            return;
        };
        let names = match used.get_ref() {
            DeValue::String(_) => vec![used],
            DeValue::Array(_) => {
                let DeValue::Array(array) = used.into_inner() else {
                    return;
                };
                array.into_iter().collect()
            }
            _ => {
                self.problems.push((
                    "`use` expects the name of a style or a list of them".into(),
                    used.span(),
                ));
                return;
            }
        };
        for name in names.into_iter().rev() {
            let span = name.span();
            let Some(name) = name.get_ref().as_str() else {
                self.problems
                    .push(("`use` expects names of styles".into(), span));
                continue;
            };
            let Some(style) = self.styles.get(name).and_then(|s| s.get_ref().as_table()) else {
                self.problems
                    .push((format!("unknown style `{name}`"), span));
                continue;
            };
            if open.iter().any(|o| o == name) {
                self.problems
                    .push((format!("the style `{name}` uses itself"), span));
                continue;
            }
            let mut style = style.clone();
            open.push(name.to_string());
            self.apply_styles(&mut style, open);
            open.pop();
            merge(table, style);
        }
    }
}

/// Adds to `table` the keys of `style` it does not have, inside sub-tables too: a style can set
/// the font family and the table its size.
pub fn merge<'i>(table: &mut DeTable<'i>, style: DeTable<'i>) {
    for (key, value) in style {
        let Some(own) = table.get_mut(key.get_ref().as_ref()) else {
            table.insert(key, value);
            continue;
        };
        // Two gradients do not mix: the table's own replaces the style's.
        if let (DeValue::Table(own), DeValue::Table(value)) = (own.get_mut(), value.into_inner())
            && !own.contains_key("gradient")
            && !value.contains_key("gradient")
        {
            merge(own, value);
        }
    }
}

/// `$name` or `$name/50`, as (name, percent). `None` for any other text: `$` is common in
/// commands and prices.
fn reference(text: &str) -> Option<(&str, Option<u8>)> {
    let text = text.strip_prefix('$')?;
    let (name, opacity) = match text.split_once('/') {
        Some((name, percent)) => (name, Some(percent.parse().ok().filter(|p| *p <= 100)?)),
        None => (text, None),
    };
    let word = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    (word && name.starts_with(|c: char| c.is_ascii_alphabetic())).then_some((name, opacity))
}

/// `#rrggbb` or `#rrggbbaa` with its opacity replaced.
fn with_opacity(hex: &str, percent: u8) -> Option<String> {
    crate::render::Color::from_hex(hex)?;
    let alpha = (f32::from(percent) * 2.55).round() as u8;
    Some(format!("{}{alpha:02x}", &hex[..7]))
}

#[cfg(test)]
mod tests {
    use crate::config::ClickAction;
    use crate::config::load::{Loaded, parse};
    use crate::render::{Color, Corners, Paint};

    fn ok(text: &str) -> crate::config::Config {
        let Loaded { config, errors, .. } = parse(text);
        assert!(errors.is_empty(), "{errors:?}");
        config
    }

    #[test]
    fn a_variable_holds_any_value() {
        let config = ok(r##"
            [vars]
            base = "#102030"
            card = "$base"
            round = 14
            text = { family = "Inter", size = 20 }
            fade = { gradient = ["$base", "$base/0"] }

            [clock]
            background = "$card/50"
            foreground = "$fade"
            radius = "$round"
            font = "$text"
            "##);
        let clock = config.clock.unwrap();
        assert_eq!(
            clock.background,
            Color::rgba(0x10, 0x20, 0x30, 128.0 / 255.0)
        );
        assert_eq!(clock.radius, Corners::from(14.0));
        assert_eq!(
            (clock.font.family.as_str(), clock.font.size),
            ("Inter", 20.0)
        );
        let Paint::Linear { stops, .. } = clock.foreground else {
            panic!("{:?}", clock.foreground);
        };
        assert_eq!(stops.as_slice()[1].color.a, 0.0);
    }

    #[test]
    fn a_style_gives_the_keys_the_section_leaves_out() {
        let config = ok(r##"
            [vars]
            accent = "#ff0000"

            [styles.base]
            radius = 3
            margin = 40
            font = { family = "Inter", weight = 300 }

            [styles.card]
            use = "base"
            radius = 20
            background = "$accent"

            [clock]
            use = "card"
            margin = 7
            font = { size = 30 }

            [[widgets]]
            use = ["base", "card"]
            kind = "cpu"
            "##);
        let clock = config.clock.unwrap();
        assert_eq!(clock.margin, 7.0);
        assert_eq!(clock.radius, Corners::from(20.0));
        assert_eq!(clock.background, Color::rgba(0xff, 0, 0, 1.0));
        assert_eq!((clock.font.size, clock.font.weight), (30.0, 300));
        assert_eq!(config.widgets[0].radius, Corners::from(20.0));
        assert_eq!(config.widgets[0].margin, 40.0);
    }

    #[test]
    fn mistakes_are_reported_where_they_are() {
        for (text, line, expected) in [
            ("[clock]\nbackground = \"$nope\"", "line 2", "`$nope`"),
            ("[clock]\nuse = \"nope\"", "line 2", "`nope`"),
            (
                "[vars]\na = \"$b\"\nb = \"$a\"\n[clock]\nbackground = \"$a\"",
                "line 3",
                "itself",
            ),
            (
                "[styles.a]\nuse = \"a\"\n[clock]\nuse = \"a\"",
                "line 2",
                "itself",
            ),
            (
                "[vars]\nn = 3\n[clock]\nmargin = \"$n/50\"",
                "line 4",
                "opacity",
            ),
            // A wrong value from a variable is reported where it is used, one from a style in
            // the style.
            (
                "[vars]\nn = -3\n[clock]\nmargin = \"$n\"",
                "line 4",
                "negative",
            ),
            (
                "[styles.a]\nmargin = -3\n[clock]\nuse = \"a\"",
                "line 2",
                "negative",
            ),
        ] {
            let errors = parse(text).errors;
            assert!(
                errors
                    .iter()
                    .any(|e| e.contains(line) && e.contains(expected)),
                "{text}: {errors:?}"
            );
        }
    }

    #[test]
    fn other_texts_with_a_dollar_are_left_alone() {
        let config = ok(r##"
            [vars]
            a = "b"

            [[widgets]]
            kind = "cpu"
            icon = "$$a"
            format = "$5 {usage}"
            on_click = "$env:TEMP"
            "##);
        let widget = &config.widgets[0];
        assert_eq!(widget.icon, "$a");
        assert_eq!(widget.format(), "$5 {usage}");
        assert_eq!(
            widget.on_click,
            Some(ClickAction::Launch("$env:TEMP".into()))
        );
    }
}
