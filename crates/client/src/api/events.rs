//! The events of the project's log.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::event::EventKind;
use yw_domain::handle::Handle;
use yw_domain::ids::{EventId, MemberId};

use crate::api::Message;

/// An event of the project's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Its position in the log.
    pub id: EventId,
    /// When it happened.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// `kind` and `payload`.
    #[serde(flatten)]
    pub kind: EventKind,
    /// The handle of every member the payload names, keyed by id.
    pub members: BTreeMap<MemberId, Handle>,
    /// The message a `message_posted` event announces, on the event stream only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
}

/// `GET /v1/events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPage {
    /// Oldest first.
    pub events: Vec<Event>,
    /// The cursor for the next page; `None` while the log is empty.
    pub next: Option<EventId>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_event_reads_its_kind_payload_and_the_handles_it_names() {
        let event: Event = serde_json::from_value(json!({
            "id": 12, "at": "2026-01-02T03:04:05Z", "kind": "message_posted",
            "payload": {"thread": 4, "message": 5, "author": 7},
            "members": {"7": "alice"}
        }))
        .unwrap();
        assert_eq!(event.id, EventId(12));
        assert_eq!(event.members[&MemberId(7)].as_str(), "alice");
        assert!(matches!(event.kind, EventKind::MessagePosted(_)));
        assert!(event.message.is_none());
    }
}
