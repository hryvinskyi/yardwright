//! An event of an item's history, which a newer server may write in a way this client does not
//! know.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use time::OffsetDateTime;

use yw_domain::ids::EventId;

use super::Event;

/// An event of an item's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryEvent {
    /// One this client reads whole.
    Known(Box<Event>),
    /// One only a newer client does: its kind, or something it says, is not known here.
    Newer(NewerEvent),
}

/// An event a newer client reads: its id, when it happened, its name, and all of it as it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewerEvent {
    id: EventId,
    at: OffsetDateTime,
    kind: String,
    sent: Value,
}

/// What every event says, whatever its kind.
#[derive(Deserialize)]
struct Named {
    id: EventId,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    kind: String,
}

/// Whether `read` holds every field of `sent`, however deep.
fn holds_all(read: &Value, sent: &Value) -> bool {
    match (read, sent) {
        (Value::Object(read), Value::Object(sent)) => sent
            .iter()
            .all(|(field, value)| read.get(field).is_some_and(|read| holds_all(read, value))),
        (Value::Array(read), Value::Array(sent)) => {
            read.len() == sent.len()
                && read
                    .iter()
                    .zip(sent)
                    .all(|(read, sent)| holds_all(read, sent))
        }
        _ => true,
    }
}

impl HistoryEvent {
    /// The id of the event.
    pub fn id(&self) -> EventId {
        match self {
            Self::Known(event) => event.id,
            Self::Newer(event) => event.id,
        }
    }

    /// When it happened.
    pub fn at(&self) -> OffsetDateTime {
        match self {
            Self::Known(event) => event.at,
            Self::Newer(event) => event.at,
        }
    }

    /// The name of what happened.
    pub fn name(&self) -> &str {
        match self {
            Self::Known(event) => event.kind.name(),
            Self::Newer(event) => &event.kind,
        }
    }

    /// What was done, to be read after the name of who did it.
    pub fn words(&self) -> String {
        match self {
            Self::Known(event) => event.kind.words(&event.members),
            Self::Newer(event) => event.kind.replace('_', " "),
        }
    }
}

impl<'de> Deserialize<'de> for HistoryEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let sent = Value::deserialize(deserializer)?;
        if let Ok(event) = Event::deserialize(&sent) {
            let read = serde_json::to_value(&event).map_err(D::Error::custom)?;
            if holds_all(&read, &sent) {
                return Ok(Self::Known(Box::new(event)));
            }
        }
        let Named { id, at, kind } = Named::deserialize(&sent).map_err(D::Error::custom)?;
        Ok(Self::Newer(NewerEvent { id, at, kind, sent }))
    }
}

impl Serialize for HistoryEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known(event) => event.serialize(serializer),
            Self::Newer(event) => event.sent.serialize(serializer),
        }
    }
}
