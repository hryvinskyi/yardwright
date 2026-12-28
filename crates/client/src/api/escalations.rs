//! The escalations: one asked for, and those that wait for an arbiter.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::escalation::{EscalationReason, EscalationSubject};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MessageId, ThreadId};
use yw_domain::slot::SlotName;

/// An escalation that waits for an arbiter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenEscalation {
    /// What it is about.
    pub subject: EscalationSubject,
    /// How the subject reads.
    pub about: String,
    /// Who escalated; for one yw raised on its own, the member it is recorded for, who asked
    /// nothing.
    pub by: Handle,
    /// Whether yw raised it on its own, nobody having asked. A server that does not say raised
    /// none.
    #[serde(default)]
    pub raised_by_dibs: bool,
    /// The arbiters it waits for.
    pub arbiters: Vec<Handle>,
    /// Its conversation.
    pub thread_id: ThreadId,
    /// Its message, which an arbiter acknowledges.
    pub message_id: MessageId,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// `POST /v1/escalations`'s body: one subject and the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EscalationRequest {
    /// A work item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// A slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotName>,
    /// A conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    /// Why.
    pub reason: EscalationReason,
}

impl EscalationRequest {
    /// The request about `subject`.
    pub fn about(subject: EscalationSubject, reason: EscalationReason) -> Self {
        let mut request = Self {
            item: None,
            slot: None,
            thread: None,
            reason,
        };
        match subject {
            EscalationSubject::Item(item) => request.item = Some(item),
            EscalationSubject::Slot(slot) => request.slot = Some(slot),
            EscalationSubject::Thread(thread) => request.thread = Some(thread),
        }
        request
    }
}

/// An escalation sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalationSent {
    /// Its conversation.
    pub thread_id: ThreadId,
    /// Its message.
    pub message_id: MessageId,
    /// The arbiters it reached.
    pub arbiters: Vec<Handle>,
    /// Everyone it reached.
    pub reached: Vec<Handle>,
}

/// `POST /v1/escalations`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escalated {
    /// The escalation.
    pub escalation: EscalationSent,
}
