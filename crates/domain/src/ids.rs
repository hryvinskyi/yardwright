//! Identifiers of the stored records. Every id is a number handed out by the id generator port; the
//! domain never makes one up.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            /// The number behind the id.
            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(
    /// A project: the namespace every other record belongs to.
    ProjectId
);
id_type!(
    /// A member of a project.
    MemberId
);
id_type!(
    /// An invitation into a project.
    InvitationId
);
id_type!(
    /// One running agent process (or browser or MCP server) of a member.
    SessionId
);
id_type!(
    /// A work item, addressed by this local id in every URL.
    ItemId
);
id_type!(
    /// A hold on a work item: a reason it is not ready.
    HoldId
);
id_type!(
    /// A note on a work item.
    NoteId
);
id_type!(
    /// A file attached to a work item.
    FileId
);
id_type!(
    /// A document of a project's knowledge base.
    DocumentId
);
id_type!(
    /// One version of a document. Of two versions of a project the later one has the greater number.
    VersionId
);
id_type!(
    /// Something a member asked of their own machine from the browser.
    RunOrderId
);
id_type!(
    /// Something a member asked of the machine of a run of theirs while they look at the run.
    RunAskId
);
id_type!(
    /// An ask of a checkout that listens how its runs work.
    SetupAskId
);
id_type!(
    /// A candidate put before those who may approve it.
    ProposalId
);
id_type!(
    /// An edition of a document that somebody has to judge.
    ConflictId
);
id_type!(
    /// That somebody checked what a paragraph of a document says. Of two checks the later one has the greater
    /// number.
    CheckId
);
id_type!(
    /// A conversation.
    ThreadId
);
id_type!(
    /// One message of a conversation.
    MessageId
);
id_type!(
    /// A position in the project's append-only event log; later events have larger ids.
    EventId
);
id_type!(
    /// A stored grant.
    GrantId
);
id_type!(
    /// One run of a command under a slot hold: what that run's heartbeats and its release name.
    RunId
);
id_type!(
    /// A member's place in a slot's queue; places taken at the same moment are ordered by it.
    WaiterId
);
id_type!(
    /// A notification: one thing a member is told about outside their sessions.
    NotificationId
);
id_type!(
    /// One message sent to a member's channel, which may tell about several notifications.
    BatchId
);
id_type!(
    /// One write waiting to be made, or made, in the outside tracker, numbered in the order it
    /// was filed.
    ActionId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_order_and_print_as_their_number() {
        assert!(EventId(2) > EventId(1));
        assert_eq!(ItemId(42).to_string(), "42");
        assert_eq!(MemberId(7).get(), 7);
    }
}
