//! The ports: what the use cases need from the world outside, as traits this crate owns. Adapters
//! implement them and the composition roots inject them; no use case names an adapter.

mod archive;
mod files;
mod forge_rows;
mod ingest_rows;
mod news;
mod notes;
mod notify;
mod outbox;
mod run_orders;
mod run_pictures;
mod run_rows;
mod search;
mod store;
mod subtasks;
mod tracker;
mod tracker_reads;
mod tracker_writes;

pub use archive::{
    ArchiveError, ArrivalTx, ArrivingProject, DepartingProject, ProjectArchives, Written,
};
pub use files::FileRows;
pub use forge_rows::{
    ComparedBranch, DefaultBranch, ForgeRows, ResolvedCommit, SeenPull, WrittenStatus,
};
pub use ingest_rows::{DeploymentProgress, MergedPull, SeenDeployment, TrackerIngestRows};
pub use news::NewsRows;
pub use notes::NoteRows;
pub use notify::{
    ChannelRegistry, ChannelSender, FailureReason, InboxUpdate, LinkInbox, LinkUpdate, Outgoing,
    SendFailure,
};
pub use outbox::{PULLS_CURSOR, PassRecord, TrackerActionRows, TrackerStateRows};
pub use run_orders::RunOrderRows;
pub use run_pictures::{PictureStand, PictureStands, RunPictureRows};
pub use run_rows::{RunRows, StepPage, StepsOf};
pub use search::{
    EmbedError, Embedder, IndexedText, ItemIndexRows, ItemScope, ItemSimilarity, Meaning, ModelId,
    ModelIdError, SimilarItem, SimilarTo, SimilarityError, TextRole, Vector, VectorError,
};
pub use store::{
    AckRows, AskedGrantRows, ClaimRows, ClaimThreadRows, DeliveryRows, DependencyRows,
    EscalationRows, EventRows, GrantRows, ItemAggregateRows, ItemFacts, ItemRows, MemberRows,
    NotifyRows, ProjectRows, RadarRows, RaisedRows, ReportRows, SessionRows, SettingsRows,
    SlotRows, Store, StoreError, StoreResult, ThreadRows, TokenRows, Tx, UiSessionRows,
    WideAskRows, WorktreeRows,
};
pub use subtasks::SubtaskRows;
pub use tracker::{
    CredentialsError, KeyId, RefusedReason, SealError, SealedToken, StoredTrackerToken, TokenOwner,
    TokenRefusal, TokenSealer, TokenStamp, TokenTools, TokenVerifier, TrackerCredentials,
    TrackerOff, TrackerTokenRows, TrackerTokens, UsableToken, Verified, VerifyError,
};
pub use tracker_reads::{
    Allowance, BoardRow, BranchMeasure, Conditional, ConditionalRead, Deployment, DeploymentState,
    DeploymentStatus, Etag, EtagError, ForgePull, IssueListing, IssueState, LineSide, ListedState,
    MOST_PULL_FILES, MOST_RUNS, MOST_TALK_CHARS, MOST_TALK_COMMENTS, MOST_TALKS, PullRead, Read,
    ReviewReader, ReviewTalk, ReviewTalks, TalkComment, TrackedComment, TrackedIssue, TrackerForge,
    TrackerIngest,
};
pub use tracker_writes::{
    BoardCatalog, BoardField, BoardShape, IssueAt, NewIssue, Pacer, Tracker, TrackerError,
};

use time::OffsetDateTime;

use yw_domain::ids::{EventId, ProjectId};
use yw_domain::notify::ConfirmCode;

use crate::token::{SecretToken, TokenHash};

/// The current time. Nothing in this crate reads the system clock.
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> OffsetDateTime;
}

/// Ids for new records of every kind except events, whose ids the store assigns in log order.
///
/// Every id fits in 63 bits: it lies in `1..=i64::MAX`. A store may keep ids as signed 64-bit
/// integers and refuses a record whose id is outside that range.
pub trait IdGen: Send + Sync {
    /// A number in `1..=i64::MAX` that no record of any project has used, nor will be handed out
    /// again.
    fn next(&self) -> u64;
}

/// New secrets. Nothing in this crate reads a random source.
pub trait TokenGenerator: Send + Sync {
    /// A fresh secret of at least 256 random bits, in the shape [`SecretToken::parse`] accepts.
    fn generate(&self) -> SecretToken;
}

/// The hash secrets are stored and looked up by.
pub trait TokenHasher: Send + Sync {
    /// The hash of a secret; equal secrets give equal hashes.
    fn hash(&self, token: &SecretToken) -> TokenHash;

    /// The hash of a confirmation code; equal codes give equal hashes, and no code's hash is the
    /// hash of a secret.
    fn hash_code(&self, code: &ConfirmCode) -> TokenHash;
}

/// Wakes whoever follows a project's event log. Called only after a transaction that appended events
/// committed; a follower reads the events from the store by cursor, so a lost wake-up loses nothing.
pub trait EventNotifier: Send + Sync {
    /// The project's log grew; `last` is the newest event the transaction appended.
    fn notify(&self, project: ProjectId, last: EventId);
}
