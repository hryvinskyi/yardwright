//! What the events of conversations and escalations tell.

use serde::{Deserialize, Serialize};

use crate::area::QualifiedArea;
use crate::escalation::EscalationSubject;
use crate::ids::{ItemId, MemberId, MessageId, ThreadId};

/// A conversation started. Carries no subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadStarted {
    /// The thread.
    pub thread: ThreadId,
    /// Who started it; `None` for yw.
    pub author: Option<MemberId>,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
}

/// A message was posted. Carries no body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePosted {
    /// The thread.
    pub thread: ThreadId,
    /// The message.
    pub message: MessageId,
    /// Who wrote it; `None` for yw.
    pub author: Option<MemberId>,
}

/// A recipient acknowledged a message. Carries the ids and the member only, like the message
/// events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acked {
    /// The thread of the message.
    pub thread: ThreadId,
    /// The message.
    pub message: MessageId,
    /// The recipient who acknowledged it.
    pub by: MemberId,
}

/// The project's arbiters were asked to settle something: by a member, by yw for a member, or by
/// yw on its own. Carries no reason; the conversation it started holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escalated {
    /// What it is about.
    pub subject: EscalationSubject,
    /// The member who escalated; for one yw raised on its own, the member it is recorded for, one
    /// of its parties, who asked nothing.
    pub by: MemberId,
    /// Whether yw raised it on its own, nobody having asked. An event stored without it was asked
    /// for.
    #[serde(default)]
    pub by_dibs: bool,
}

/// Why a request to hand an area over could not be escalated. Serialised as `no_arbiters`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnescalatedReason {
    /// The project names no arbiter, other than the member it would be sent for, who is a person
    /// of the project.
    NoArbiters,
}

/// A request to hand an area over that could not be escalated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YieldUnescalated {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the debt claim that holds it.
    pub from: ItemId,
    /// The item of the claim that waits for it.
    pub to: ItemId,
    /// Why.
    pub reason: UnescalatedReason,
}

/// An admin deleted a conversation. Carries the id only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDeleted {
    /// The conversation.
    pub thread: ThreadId,
    /// The admin; `None` when the service's operator did it from the server's command line.
    pub by: Option<MemberId>,
}
