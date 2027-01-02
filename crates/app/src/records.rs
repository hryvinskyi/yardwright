//! The records the store keeps and the use cases read and write. Each holds validated values only, so
//! a record read back from the store is as valid as the one written.

mod documents;
mod grants;
mod items;
mod live;
mod members;
mod news;
mod notes;
mod notify;
mod projects;
mod queue;
mod sessions;
mod statements;
mod threads;

use yw_domain::ids::EventId;

pub use crate::source_key::{SourceKey, SourceKeyError};
pub use documents::{
    ConflictFilter, DocumentAt, DocumentFilter, DocumentSending, DocumentsWithPaths,
    ListedDocument, VersionContent,
};
pub use grants::{AskedGrantRecord, GrantRecord, WideAskRecord};
pub use items::{
    CompletionRecord, GivenEvidence, ItemFilter, ItemRecord, ItemTimes, KeptLabel, KeptQa,
    PublishedFilter,
};
pub use live::{LiveDue, LiveEdit, LiveMark, LiveState};
pub use members::{MemberRecord, TokenRecord, UiSessionRecord};
pub use news::{FollowedBy, StoredNews, WhichNews};
pub use notes::{GivenReaction, StoredNote};
pub use notify::{
    BotMessage, ChannelRecord, ChannelState, DueSend, NotificationRecord, NotificationState,
    RaisedMessage, RunQuestionDelivery, SendGroup, SendRecord, SendState,
};
pub use projects::{Closed, InProject, Moved, ProjectRecord, ToldClosed};
pub use queue::{QueueFilter, QueuePosition, QueuedItem};
pub use sessions::SessionRecord;
pub use statements::{CheckFilter, CheckSending};
pub use threads::{
    ClaimThread, EscalationRecord, MessageRecord, ReadMark, ThreadActivity, ThreadRecord,
    ThreadSummary, WrittenBy,
};

/// What removing a project's old events did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrunedEvents {
    /// How many went.
    pub count: u64,
    /// The newest id among them, if any went.
    pub through: Option<EventId>,
}
