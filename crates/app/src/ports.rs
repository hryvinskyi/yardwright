//! The ports: what the use cases need from the world outside, as traits this crate owns. Adapters
//! implement them and the composition roots inject them; no use case names an adapter.

mod archive;
mod channel_rows;
mod claims;
mod code_proofs;
mod deliveries;
mod dependencies;
mod documents;
mod erasing;
mod escalations;
mod events;
mod evidence;
mod files;
mod first_steps;
mod forge_rows;
mod grants;
mod holds;
mod ingest_rows;
mod invitations;
mod item_keys;
mod item_links;
mod item_states;
mod items;
mod labels;
mod live;
mod mailer;
mod members;
mod news;
mod notes;
mod notify;
mod notify_rows;
mod offload;
mod outbox;
mod pacer;
mod projects;
mod proposals;
mod queue;
mod radar;
mod reports;
mod review_talks;
mod run_changes;
mod run_list;
mod run_marks;
mod run_orders;
mod run_pictures;
mod run_question_rows;
mod run_rows;
mod run_steps;
mod run_words;
mod saved_texts;
mod search;
mod sessions;
mod slots;
mod statements;
mod store;
mod subtasks;
mod threads;
mod tracker;
mod tracker_forge;
mod tracker_reads;
mod tracker_writes;
mod wide_asks;
mod word_pictures;
mod worktrees;

pub use archive::{
    ArchiveError, ArrivalTx, ArrivingProject, DepartingProject, ProjectArchives, Written,
};
pub use channel_rows::ChannelRows;
pub use claims::ClaimRows;
pub use code_proofs::{AddressAnswer, AddressAsked, CodeProofs, CodeToday, FoundAddress, Holds};
pub use deliveries::DeliveryRows;
pub use dependencies::DependencyRows;
pub use documents::{DocumentConflictRows, DocumentRows, DocumentVersionRows, HistoryPacking};
pub use erasing::{Erased, ProjectErasing};
pub use escalations::EscalationRows;
pub use events::EventRows;
pub use evidence::EvidenceRows;
pub use files::FileRows;
pub use first_steps::FirstStepRows;
pub use forge_rows::{
    ComparedBranch, DefaultBranch, ForgeRows, ResolvedCommit, SeenPull, WrittenStatus,
};
pub use grants::{AskedGrantRows, GrantRows};
pub use holds::HoldRows;
pub use ingest_rows::{DeploymentProgress, MergedPull, SeenDeployment, TrackerIngestRows};
pub use invitations::InvitationRows;
pub use item_keys::ItemKeyRows;
pub use item_links::ItemLinkRows;
pub use item_states::ItemStateRows;
pub use items::{ItemFacts, ItemRows};
pub use labels::LabelRows;
pub use live::{JointLook, JointText, JointTexts, JointTurn, LiveDocumentRows};
pub use mailer::{Letter, Mailer};
pub use members::{MemberRows, TokenRows, UiSessionRows};
pub use news::NewsRows;
pub use notes::NoteRows;
pub use notify::{
    ChannelRegistry, ChannelSender, FailureReason, InboxUpdate, LinkInbox, LinkUpdate, Outgoing,
    SendFailure,
};
pub use notify_rows::NotifyRows;
pub use offload::Offload;
pub(crate) use offload::aside;
pub use outbox::{PULLS_CURSOR, PassRecord, TrackerActionRows, TrackerStateRows};
pub use pacer::Pacer;
pub use projects::{ProjectRows, SettingsRows};
pub use proposals::{OpenProposal, ProposalRows, ProposalsListed, PublicationEnd};
pub use queue::QueueRows;
pub use radar::RadarRows;
pub use reports::ReportRows;
pub use review_talks::{
    LineSide, MOST_TALK_CHARS, MOST_TALK_COMMENTS, MOST_TALKS, ReviewReader, ReviewTalk,
    ReviewTalks, TalkComment,
};
pub use run_changes::RunChangeRows;
pub use run_list::RunListRows;
pub use run_marks::RunMarkRows;
pub use run_orders::RunOrderRows;
pub use run_pictures::{PictureStand, PictureStands, RunPictureRows};
pub use run_question_rows::RunQuestionRows;
pub use run_rows::RunRows;
pub use run_steps::{RunStepRows, StepPage, StepsOf};
pub use run_words::RunWordRows;
pub use saved_texts::SavedTextRows;
pub use search::{
    EmbedError, Embedder, IndexedText, ItemIndexRows, ItemScope, ItemSimilarity, Meaning, ModelId,
    ModelIdError, SimilarItem, SimilarTo, SimilarityError, TextRole, Vector, VectorError,
};
pub use sessions::SessionRows;
pub use slots::SlotRows;
pub use statements::StatementRows;
pub use store::{Store, StoreError, StoreResult, Tx};
pub use subtasks::SubtaskRows;
pub use threads::{AckRows, ClaimThreadRows, RaisedRows, ThreadRows};
pub use tracker::{
    CredentialsError, KeyId, RefusedReason, SealError, SealedToken, StoredTrackerToken, TokenOwner,
    TokenRefusal, TokenSealer, TokenStamp, TokenTools, TokenVerifier, TrackerCredentials,
    TrackerOff, TrackerTokenRows, TrackerTokens, UsableToken, Verified, VerifyError,
};
pub use tracker_forge::{
    BranchMeasure, ForgePull, MOST_PULL_FILES, MOST_RUNS, PullRead, TrackerForge,
};
pub use tracker_reads::{
    Allowance, BoardRow, Conditional, ConditionalRead, Deployment, DeploymentState,
    DeploymentStatus, Etag, EtagError, IssueListing, IssueState, ListedState, Read, TrackedComment,
    TrackedIssue, TrackerIngest,
};
pub use tracker_writes::{
    BoardCatalog, BoardField, BoardShape, IssueAt, NewIssue, Tracker, TrackerError,
};
pub use wide_asks::WideAskRows;
pub use word_pictures::{KeptWordPicture, WordPictureRows};
pub use worktrees::WorktreeRows;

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
