use std::fmt::Write;
use std::str::FromStr;

use crate::model::LocalTime;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(String),
    Hour,
    Minute,
    Second,
}

/// A strftime-like time format, validated once when the config is read so that rendering
/// never has to deal with an invalid one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeFormat(Vec<Token>);

impl FromStr for TimeFormat {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut tokens = Vec::new();
        let mut literal = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                literal.push(c);
                continue;
            }
            let token = match chars.next() {
                Some('H') => Token::Hour,
                Some('M') => Token::Minute,
                Some('S') => Token::Second,
                Some('%') => {
                    literal.push('%');
                    continue;
                }
                Some(other) => {
                    return Err(format!(
                        "unknown code `%{other}` (expected %H, %M, %S or %%)"
                    ));
                }
                None => {
                    return Err("`%` at the end of the format (write %% for a literal %)".into());
                }
            };
            if !literal.is_empty() {
                tokens.push(Token::Literal(std::mem::take(&mut literal)));
            }
            tokens.push(token);
        }
        if !literal.is_empty() {
            tokens.push(Token::Literal(literal));
        }
        Ok(Self(tokens))
    }
}

impl Default for TimeFormat {
    fn default() -> Self {
        "%H:%M:%S".parse().expect("default format is valid")
    }
}

impl TimeFormat {
    pub fn format(&self, time: LocalTime) -> String {
        let mut out = String::new();
        for token in &self.0 {
            let _ = match token {
                Token::Literal(text) => write!(out, "{text}"),
                Token::Hour => write!(out, "{:02}", time.hour),
                Token::Minute => write!(out, "{:02}", time.minute),
                Token::Second => write!(out, "{:02}", time.second),
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: LocalTime = LocalTime {
        hour: 7,
        minute: 3,
        second: 9,
        year: 2026,
        month: 1,
        day: 5,
        weekday: 1,
    };

    fn format(text: &str) -> String {
        text.parse::<TimeFormat>().unwrap().format(TIME)
    }

    #[test]
    fn formats_zero_padded_fields() {
        assert_eq!(format("%H:%M:%S"), "07:03:09");
        assert_eq!(format("%Hh%M"), "07h03");
    }

    #[test]
    fn keeps_literals_and_escaped_percent() {
        assert_eq!(format("il est %H:%M (100%%)"), "il est 07:03 (100%)");
        assert_eq!(format(""), "");
    }

    #[test]
    fn rejects_unknown_codes_and_trailing_percent() {
        assert!("%H:%Y".parse::<TimeFormat>().unwrap_err().contains("%Y"));
        assert!("%H:%".parse::<TimeFormat>().is_err());
    }

    #[test]
    fn default_shows_seconds() {
        assert_eq!(TimeFormat::default().format(TIME), "07:03:09");
    }
}
