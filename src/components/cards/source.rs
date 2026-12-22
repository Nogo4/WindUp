//! The readings a card refers to by name (`cpu.usage`, `disk.D.free`, `volume.muted`).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::Error as NameError;

use crate::components::slider::SliderKind;
use crate::components::widgets::reading::{self, Options, Reading};
use crate::config::{self, CardConfig, Sample, When, WidgetConfig, WidgetKind, parse_format_with};
use crate::model::{State, Topic};
use crate::render::{TextMeasurer, TextStyle};

const UNAVAILABLE: &str = "unavailable";

/// Index of a reading in `Sources`.
type SourceId = usize;

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    Field(SourceId, &'static str),
}

/// A number to follow: a field of a reading, or its percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Value {
    source: SourceId,
    field: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Condition {
    /// The pointer is over the block.
    Hover,
    State(SourceId, &'static str),
    Range {
        value: Value,
        from: f32,
        below: f32,
    },
}

struct Source {
    options: Options,
    /// What the card refers to: a change of anything else is not worth a redraw.
    fields: Vec<&'static str>,
    states: Vec<&'static str>,
    percent: bool,
    reading: Option<Reading>,
}

pub struct Sources {
    /// Every option but the kind and the drive.
    template: WidgetConfig,
    list: Vec<Source>,
    /// Something else than a reading comes from the media player.
    pub needs_media: bool,
    /// What the controls of the card need: they work only while their source runs.
    pub controls: Vec<Topic>,
}

impl Sources {
    pub fn new(config: &CardConfig) -> Self {
        Self {
            template: WidgetConfig {
                decimals: config.decimals,
                max_length: config.max_length,
                units: config.units,
                max_rate: config.max_rate,
                labels: config.labels.clone(),
                ..WidgetConfig::default()
            },
            list: Vec::new(),
            needs_media: false,
            controls: Vec::new(),
        }
    }

    /// The reading `name` starts with, and what follows it.
    fn source<'n>(&mut self, name: &'n str) -> Result<(SourceId, Option<&'n str>), String> {
        let (kind, mut rest) = match name.split_once('.') {
            Some((kind, rest)) => (kind, Some(rest)),
            None => (name, None),
        };
        let kind = WidgetKind::deserialize(IntoDeserializer::<NameError>::into_deserializer(kind))
            .map_err(|e| format!("`{name}`: {e}"))?;
        let mut drive = self.template.drive;
        if kind == WidgetKind::Disk
            && let Some(after) = rest
        {
            let (first, next) = match after.split_once('.') {
                Some((first, next)) => (first, Some(next)),
                None => (after, None),
            };
            if let [letter] = first.as_bytes()
                && letter.is_ascii_alphabetic()
            {
                drive = letter.to_ascii_uppercase().into();
                rest = next;
            }
        }
        let found = self
            .list
            .iter()
            .position(|s| (s.options.kind, s.options.drive) == (kind, drive));
        let id = found.unwrap_or_else(|| {
            self.list.push(Source {
                options: Options::new(&WidgetConfig {
                    kind,
                    drive,
                    ..self.template.clone()
                }),
                fields: Vec::new(),
                states: Vec::new(),
                percent: false,
                reading: None,
            });
            self.list.len() - 1
        });
        Ok((id, rest))
    }

    fn field(&mut self, name: &str) -> Result<(SourceId, &'static str, Sample), String> {
        let (id, field) = self.source(name)?;
        let source = &mut self.list[id];
        let fields = source.options.kind.fields();
        let found = fields.iter().find(|(f, _)| Some(*f) == field);
        let Some(&(field, sample)) = found else {
            let names: Vec<&str> = fields.iter().map(|(f, _)| *f).collect();
            return Err(format!(
                "`{name}`: expected one of these after the name of the reading: {}",
                names.join(", ")
            ));
        };
        if !source.fields.contains(&field) {
            source.fields.push(field);
        }
        Ok((id, field, sample))
    }

    pub fn pieces(&mut self, format: &str) -> Result<Vec<Piece>, String> {
        let mut found = Vec::new();
        let pieces = parse_format_with(format, |name| {
            let (id, field, _) = self.field(name)?;
            found.push((id, field));
            Ok(())
        })?;
        let mut found = found.into_iter();
        Ok(pieces
            .into_iter()
            .filter_map(|piece| match piece {
                config::Piece::Text(text) => Some(Piece::Text(text)),
                // Checked one by one above, in this order.
                config::Piece::Field(_) => found.next().map(|(id, f)| Piece::Field(id, f)),
            })
            .collect())
    }

    pub fn value(&mut self, name: &str) -> Result<Value, String> {
        let (source, rest) = self.source(name)?;
        if rest.is_none() {
            self.list[source].percent = true;
            return Ok(Value {
                source,
                field: None,
            });
        }
        let (source, field, sample) = self.field(name)?;
        if !matches!(sample, Sample::Digits(_) | Sample::Decimal(_)) {
            return Err(format!("`{name}` is not a number"));
        }
        Ok(Value {
            source,
            field: Some(field),
        })
    }

    /// What dragging a gauge that follows `name` changes.
    pub fn slider(&mut self, name: &str) -> Result<SliderKind, String> {
        let (source, field) = self.source(name)?;
        match (SliderKind::of(self.list[source].options.kind), field) {
            (Some(kind), None) => Ok(kind),
            (Some(SliderKind::Volume), Some("level")) => Ok(SliderKind::Volume),
            _ => Err("only a `volume` or `media` gauge can `drag`".into()),
        }
    }

    pub fn conditions(&mut self, when: &When) -> Result<Vec<Condition>, String> {
        let mut conditions = Vec::new();
        match when.is.as_deref() {
            Some("hover") => conditions.push(Condition::Hover),
            Some(name) => {
                let (id, state) = self.source(name)?;
                let source = &mut self.list[id];
                let known = source.options.kind.states().iter().chain([&UNAVAILABLE]);
                let Some(state) = known.clone().find(|s| Some(**s) == state) else {
                    let known: Vec<&str> = known.copied().collect();
                    return Err(format!(
                        "`{name}` is not a state, expected one of these after the name of the \
                         reading: {}",
                        known.join(", ")
                    ));
                };
                source.states.push(state);
                conditions.push(Condition::State(id, state));
            }
            None => {}
        }
        match (&when.value, when.from, when.below) {
            (None, None, None) => {}
            (Some(_), None, None) => return Err("`value` needs `from`, `below` or both".into()),
            (None, ..) => return Err("`from` and `below` need a `value` to compare".into()),
            (Some(name), from, below) => conditions.push(Condition::Range {
                value: self.value(name)?,
                from: from.unwrap_or(f32::NEG_INFINITY),
                below: below.unwrap_or(f32::INFINITY),
            }),
        }
        if conditions.is_empty() {
            return Err("each `when` needs `is` or `value`".into());
        }
        Ok(conditions)
    }

    /// A renamed word must be one that a reading of the card can show.
    pub fn check_labels(&self, labels: &BTreeMap<String, String>) -> Result<(), String> {
        let known: Vec<&str> = self
            .list
            .iter()
            .flat_map(|s| s.options.kind.labels())
            .collect();
        match labels.keys().find(|word| !known.contains(&word.as_str())) {
            Some(word) => Err(format!(
                "labels: `{word}` is not a word this card shows, expected one of: {}",
                known.join(", ")
            )),
            None => Ok(()),
        }
    }

    pub fn topics(&self) -> Vec<Topic> {
        let mut topics = Vec::new();
        let media: &[Topic] = if self.needs_media {
            &[Topic::Media]
        } else {
            &[]
        };
        let readings = self
            .list
            .iter()
            .flat_map(|s| reading::topics(s.options.kind));
        for topic in readings.chain(media).chain(&self.controls) {
            if !topics.contains(topic) {
                topics.push(*topic);
            }
        }
        topics
    }

    /// `pieces` with the widest value each field can take.
    pub fn widest(
        &self,
        pieces: &[Piece],
        style: &TextStyle,
        measurer: &dyn TextMeasurer,
    ) -> anyhow::Result<String> {
        let mut text = String::new();
        for piece in pieces {
            let (id, field) = match piece {
                Piece::Text(piece) => {
                    text.push_str(piece);
                    continue;
                }
                Piece::Field(id, field) => (*id, *field),
            };
            let options = &self.list[id].options;
            let sample = options.kind.fields().iter().find(|(f, _)| *f == field);
            let mut widest = (String::new(), -1.0);
            for candidate in sample.map_or(Vec::new(), |(_, s)| options.candidates(*s)) {
                let width = measurer.measure(&candidate, style)?.width;
                if width > widest.1 {
                    widest = (candidate, width);
                }
            }
            text.push_str(&widest.0);
        }
        Ok(text)
    }

    /// Takes the readings in. Returns whether one the card uses changed.
    pub fn update(&mut self, state: &State) -> bool {
        let mut changed = false;
        for source in &mut self.list {
            let mut reading = reading::read(state, &source.options);
            if let Some(reading) = &mut reading {
                reading.fields.retain(|(f, _)| source.fields.contains(f));
                reading.states.retain(|s| source.states.contains(s));
                if !source.percent {
                    reading.percent = 0.0;
                }
            }
            changed |= reading != source.reading;
            source.reading = reading;
        }
        changed
    }

    pub fn text(&self, pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.as_str(),
                Piece::Field(id, field) => self.shown(*id, field),
            })
            .collect()
    }

    /// Empty without a reading.
    fn shown(&self, id: SourceId, field: &str) -> &str {
        self.list[id]
            .reading
            .as_ref()
            .and_then(|r| r.fields.iter().find(|(f, _)| *f == field))
            .map_or("", |(_, text)| text)
    }

    /// `None` without a reading.
    pub fn number(&self, value: Value) -> Option<f32> {
        match value.field {
            Some(field) => self.shown(value.source, field).parse().ok(),
            None => self.list[value.source].reading.as_ref().map(|r| r.percent),
        }
    }

    pub fn holds(&self, condition: &Condition, hovered: bool) -> bool {
        match condition {
            Condition::Hover => hovered,
            Condition::State(id, state) => match &self.list[*id].reading {
                Some(reading) => reading.states.contains(state),
                None => *state == UNAVAILABLE,
            },
            Condition::Range { value, from, below } => self
                .number(*value)
                .is_some_and(|number| number >= *from && number < *below),
        }
    }
}
