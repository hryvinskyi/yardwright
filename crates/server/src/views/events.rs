//! The events of the log, as the feed answers them and as a follower receives them.

use std::collections::BTreeMap;

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedEvent;
use yw_app::use_cases::FollowedEvent;
use yw_domain::event::EventKind;
use yw_domain::handle::Handle;
use yw_domain::ids::{EventId, MemberId};
use yw_domain::item::FieldChange;

use crate::views::MessageView;

/// An event of the log: its id, time, kind and payload, in which a changed summary is given by the
/// start of each text, the handles of the members the payload
/// names, and for a follower who may read it the message a `message_posted` event announces.
#[derive(Debug, Serialize)]
pub struct EventView {
    /// Its position in the log.
    pub id: EventId,
    /// When it happened.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// `kind` and `payload`.
    #[serde(flatten)]
    pub kind: EventKind,
    /// The handle of every member the payload names, keyed by id.
    pub members: BTreeMap<MemberId, Handle>,
    /// The message announced, on the event stream only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<MessageView>,
}

impl EventView {
    /// The view of an event of the log.
    pub fn of(named: NamedEvent) -> Self {
        let mut kind = named.event.kind;
        if let EventKind::ItemChanged(changed) = &mut kind {
            let changes = std::mem::take(&mut changed.changes);
            changed.changes = changes.into_iter().map(FieldChange::shown).collect();
        }
        Self {
            id: named.event.id,
            at: named.event.at,
            kind,
            members: named.members,
            message: None,
        }
    }

    /// The view of an event as a follower receives it.
    pub fn followed(followed: FollowedEvent) -> Self {
        Self {
            message: followed.message.map(MessageView::of),
            ..Self::of(followed.event)
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use yw_app::named::NamedMessage;
    use yw_domain::ids::{MessageId, ThreadId};
    use yw_domain::message::{Body, Importance, SessionLabel};

    use super::*;

    fn handle(text: &str) -> Handle {
        Handle::parse(text).unwrap()
    }

    #[test]
    fn an_event_shows_its_kind_payload_and_the_handles_it_names() {
        use yw_app::records::MessageRecord;
        use yw_domain::event::{Event, MessagePosted};
        use yw_domain::ids::ProjectId;

        let event = Event {
            id: EventId(12),
            project: ProjectId(1),
            at: datetime!(2026-01-02 03:04:05 UTC),
            kind: EventKind::MessagePosted(MessagePosted {
                thread: ThreadId(4),
                message: MessageId(5),
                author: Some(MemberId(7)),
            }),
        };
        let named = NamedEvent {
            event,
            members: BTreeMap::from([(MemberId(7), handle("alice"))]),
        };
        let feed = serde_json::to_value(EventView::of(named.clone())).unwrap();
        assert_eq!(
            feed,
            json!({
                "id": 12, "at": "2026-01-02T03:04:05Z", "kind": "message_posted",
                "payload": {"thread": 4, "message": 5, "author": 7},
                "members": {"7": "alice"}
            })
        );
        let message = NamedMessage {
            record: MessageRecord {
                id: MessageId(5),
                thread: ThreadId(4),
                author: yw_domain::message::Author::Member(MemberId(7)),
                label: SessionLabel::parse("web").unwrap(),
                body: Body::parse("line one\nline two").unwrap(),
                importance: Importance::High,
                ack_required: true,
                created_at: datetime!(2026-01-02 03:04:05 UTC),
            },
            author: yw_app::named::AuthorName::Member(handle("alice")),
        };
        let followed = serde_json::to_value(EventView::followed(FollowedEvent {
            event: named,
            message: Some(message.clone()),
        }))
        .unwrap();
        assert_eq!(
            followed["message"],
            json!({
                "id": 5, "thread": 4, "author": "alice", "system": false, "label": "web",
                "body": "line one\nline two", "importance": "high", "ack_required": true,
                "created_at": "2026-01-02T03:04:05Z"
            })
        );
        assert!(!serde_json::to_string(&followed).unwrap().contains('\n'));

        let from_dibs = NamedMessage {
            record: MessageRecord {
                author: yw_domain::message::Author::System,
                label: SessionLabel::parse("dibs").unwrap(),
                ..message.record
            },
            author: yw_app::named::AuthorName::Dibs,
        };
        let shown = serde_json::to_value(MessageView::of(from_dibs)).unwrap();
        assert_eq!(
            (&shown["author"], &shown["system"], &shown["label"]),
            (&json!("dibs"), &json!(true), &json!("dibs")),
            "what yw wrote is from yw and from no member"
        );
    }
}
