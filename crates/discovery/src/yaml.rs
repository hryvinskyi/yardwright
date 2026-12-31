//! YAML as data: the values that stand in the text, with their lines. What an alias stands for is not put
//! in its place, so a short text stays short.

use saphyr_parser::{Event, Parser};

/// The deepest value that is read.
const DEEPEST: usize = 50;

/// A value of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    Text {
        text: String,
        line: usize,
    },
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
    /// It is said somewhere else in the file.
    Elsewhere,
}

impl Value {
    /// The first document in `text`.
    ///
    /// # Errors
    /// What is wrong with the text.
    pub(crate) fn read(text: &str) -> Result<Self, String> {
        let mut open: Vec<Open> = Vec::new();
        for event in Parser::new_from_str(text) {
            let (event, span) = event.map_err(|error| error.to_string())?;
            let done = match event {
                Event::Scalar(text, ..) => Self::Text {
                    text: text.into_owned(),
                    line: span.start.line(),
                },
                Event::Alias(_) => Self::Elsewhere,
                Event::SequenceStart(..) => {
                    open.push(Open::List(Vec::new()));
                    if open.len() > DEEPEST {
                        return Err(format!("it is more than {DEEPEST} values deep"));
                    }
                    continue;
                }
                Event::MappingStart(..) => {
                    open.push(Open::Map(Vec::new(), None));
                    if open.len() > DEEPEST {
                        return Err(format!("it is more than {DEEPEST} values deep"));
                    }
                    continue;
                }
                Event::SequenceEnd | Event::MappingEnd => match open.pop() {
                    Some(ended) => ended.value(),
                    None => continue,
                },
                Event::Nothing
                | Event::StreamStart
                | Event::StreamEnd
                | Event::DocumentStart(_)
                | Event::DocumentEnd => continue,
            };
            match open.last_mut() {
                Some(around) => around.take(done),
                None => return Ok(done),
            }
        }
        Err("it says nothing".to_owned())
    }

    /// What stands under the `key` of a map.
    pub(crate) fn at(&self, key: &str) -> Option<&Self> {
        self.entries()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value)
    }

    /// The entries of a map; none of anything else.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (&str, &Self)> {
        let entries = match self {
            Self::Map(entries) => entries.as_slice(),
            Self::Text { .. } | Self::List(_) | Self::Elsewhere => &[],
        };
        entries.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The values of a list; none of anything else.
    pub(crate) fn values(&self) -> &[Self] {
        match self {
            Self::List(values) => values,
            Self::Text { .. } | Self::Map(_) | Self::Elsewhere => &[],
        }
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            Self::List(_) | Self::Map(_) | Self::Elsewhere => None,
        }
    }

    pub(crate) fn line(&self) -> Option<usize> {
        match self {
            Self::Text { line, .. } => Some(*line),
            Self::List(_) | Self::Map(_) | Self::Elsewhere => None,
        }
    }
}

/// A value whose end was not reached yet.
enum Open {
    List(Vec<Value>),
    /// The entries, and the key whose value comes next.
    Map(Vec<(String, Value)>, Option<Value>),
}

impl Open {
    fn take(&mut self, value: Value) {
        match self {
            Self::List(values) => values.push(value),
            Self::Map(entries, key) => match key.take() {
                None => *key = Some(value),
                // A key that is no text names nothing that is looked for.
                Some(Value::Text { text, .. }) => entries.push((text, value)),
                Some(Value::List(_) | Value::Map(_) | Value::Elsewhere) => {}
            },
        }
    }

    fn value(self) -> Value {
        match self {
            Self::List(values) => Value::List(values),
            Self::Map(entries, _) => Value::Map(entries),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_does_not_become_a_large_value() {
        let text = "a: &a [x, x]\nb: &b [*a, *a]\nc: [*b, *b]";
        let value = Value::read(text).unwrap();
        assert_eq!(
            value.at("c").unwrap().values(),
            [Value::Elsewhere, Value::Elsewhere]
        );
        assert!(Value::read(&"[".repeat(60)).is_err());
        assert!(Value::read(&format!("{}x", "- ".repeat(60))).is_err());
    }
}
