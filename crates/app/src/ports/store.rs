//! The store: one unit of work at a time over every record of every project.
//!
//! A [`Tx`] from [`Store::begin`] is a transaction that writes exclusively from its start: while one
//! is open, no other writer runs, so a use case that loads rows, decides and writes inside one `Tx` decides against
//! state nobody else changes — that is what makes every compare-and-set of the domain true. Dropping
//! a `Tx` without [`Tx::commit`] discards everything it wrote. A transaction from [`Store::read`]
//! only reads, from the state committed when it started, and runs beside the writer.
//!
//! Every method takes the project first, so tenancy is in the signature. The only exceptions find a
//! record by a key unique across projects and return the project with it ([`TokenRows::token_by_hash`],
//! [`InvitationRows::invitation_by_secret`], [`UiSessionRows::ui_session`]), create, look up or list
//! projects themselves ([`ProjectRows`]), sweep expired browser sessions of every project ([`UiSessionRows::delete_expired_ui_sessions`]),
//! or find the projects whose slots are in use ([`SlotRows::busy_slot_projects`]), the worktree
//! pools with a hold ([`WorktreeRows::busy_worktree_pools`]), the projects whose claims wait for
//! areas ([`ClaimRows::pending_projects`]), the projects whose documents have links to rewrite
//! ([`DocumentRows::rewriting_projects`]) or the projects with a confirmed channel
//! ([`ChannelRows::notify_projects`]). Four more cross projects and say so in their names: the
//! Telegram link a code was sent for ([`ChannelRows::pending_link_by_code_any_project`]), whether
//! any link waits for its code ([`ChannelRows::unexpired_link_pending_any_project`]), whether any
//! question of a run waits for a reply
//! ([`RunQuestionRows::run_question_telegram_pending_any_project`]), and the sends that are due
//! ([`NotifyRows::due_send_groups_any_project`]).
//!
//! A project that takes no changes ([`ProjectRecord::closed`]) is left out of each of these that
//! finds work to do, so nothing yw does on its own reaches it: [`ProjectRows::live_project_ids`],
//! the five listings of projects and pools, and the three named for crossing projects. What finds
//! one record by its key still finds that project's: it is read here as it was.
//! [`ProjectRows::project_ids`] names it too, for what stays here until its date, and
//! [`ProjectRows::ended_project_ids`] names the ones whose time ran out, to erase them.
//!
//! [`ProjectRecord::closed`]: crate::records::ProjectRecord::closed

use async_trait::async_trait;
use thiserror::Error;

use super::channel_rows::ChannelRows;
use super::claims::ClaimRows;
use super::deliveries::DeliveryRows;
use super::dependencies::DependencyRows;
use super::documents::{DocumentConflictRows, DocumentRows, DocumentVersionRows};
use super::escalations::EscalationRows;
use super::events::EventRows;
use super::evidence::EvidenceRows;
use super::files::FileRows;
use super::first_steps::FirstStepRows;
use super::forge_rows::ForgeRows;
use super::grants::{AskedGrantRows, GrantRows};
use super::holds::HoldRows;
use super::ingest_rows::TrackerIngestRows;
use super::invitations::InvitationRows;
use super::item_keys::ItemKeyRows;
use super::item_links::ItemLinkRows;
use super::item_states::ItemStateRows;
use super::items::{ItemFacts, ItemRows};
use super::labels::LabelRows;
use super::live::LiveDocumentRows;
use super::members::{MemberRows, TokenRows, UiSessionRows};
use super::news::NewsRows;
use super::notes::NoteRows;
use super::notify_rows::NotifyRows;
use super::outbox::{TrackerActionRows, TrackerStateRows};
use super::projects::{ProjectRows, SettingsRows};
use super::proposals::ProposalRows;
use super::queue::QueueRows;
use super::radar::RadarRows;
use super::reports::ReportRows;
use super::run_changes::RunChangeRows;
use super::run_list::RunListRows;
use super::run_marks::RunMarkRows;
use super::run_orders::RunOrderRows;
use super::run_pictures::RunPictureRows;
use super::run_question_rows::RunQuestionRows;
use super::run_rows::RunRows;
use super::run_steps::RunStepRows;
use super::run_words::RunWordRows;
use super::saved_texts::SavedTextRows;
use super::search::ItemIndexRows;
use super::sessions::SessionRows;
use super::slots::SlotRows;
use super::statements::StatementRows;
use super::subtasks::SubtaskRows;
use super::threads::{AckRows, ClaimThreadRows, RaisedRows, ThreadRows};
use super::tracker::TrackerTokenRows;
use super::wide_asks::WideAskRows;
use super::word_pictures::WordPictureRows;
use super::worktrees::WorktreeRows;

/// Why the store failed. The text is for logs; people are told only that the request failed.
#[derive(Debug, Error)]
pub enum StoreError {
    /// A write broke a uniqueness rule of the store.
    #[error("a record with the same key already exists")]
    Duplicate,
    /// A stored row does not hold valid values.
    #[error("a stored record is not valid: {what}")]
    Corrupt {
        /// Which record, and what is wrong with it.
        what: String,
    },
    /// Another change held the store for longer than the adapter waits. The transaction that failed
    /// so kept nothing.
    #[error("the store is busy with another change")]
    Busy,
    /// The store failed or could not be reached.
    #[error("the store failed")]
    Backend(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The result of a store call.
pub type StoreResult<T> = Result<T, StoreError>;

/// Opens units of work.
#[async_trait]
pub trait Store: Send + Sync {
    /// Opens a transaction that writes exclusively from its start.
    ///
    /// While another transaction is open it waits for the write lock, but only for a bounded time
    /// the adapter sets; when that runs out it fails with [`StoreError::Busy`]. A use case that decides and writes opens this one, even for what it
    /// only reads.
    async fn begin(&self) -> StoreResult<Box<dyn Tx>>;

    /// Opens a transaction for reading only: it sees the records as they were committed when it
    /// started, takes no write lock, and neither waits for a writer nor holds one up. Its
    /// [`Tx::commit`] fails with [`StoreError::Backend`]; a write inside it is a mistake the store
    /// may refuse, and nothing it wrote is ever kept.
    async fn read(&self) -> StoreResult<Box<dyn Tx>>;
}

/// One unit of work over every kind of record.
#[async_trait]
pub trait Tx:
    ProjectRows
    + MemberRows
    + TokenRows
    + InvitationRows
    + ProposalRows
    + SessionRows
    + ItemRows
    + ItemStateRows
    + ItemKeyRows
    + ItemLinkRows
    + QueueRows
    + HoldRows
    + EvidenceRows
    + ItemFacts
    + ItemIndexRows
    + NewsRows
    + NoteRows
    + FileRows
    + DocumentRows
    + DocumentVersionRows
    + DocumentConflictRows
    + LiveDocumentRows
    + StatementRows
    + ClaimRows
    + RadarRows
    + DependencyRows
    + SubtaskRows
    + GrantRows
    + ThreadRows
    + ClaimThreadRows
    + AckRows
    + WideAskRows
    + AskedGrantRows
    + EscalationRows
    + SlotRows
    + WorktreeRows
    + RunRows
    + RunMarkRows
    + RunListRows
    + RunStepRows
    + RunWordRows
    + WordPictureRows
    + RunChangeRows
    + RunPictureRows
    + RunOrderRows
    + DeliveryRows
    + RaisedRows
    + ChannelRows
    + NotifyRows
    + RunQuestionRows
    + EventRows
    + ReportRows
    + SettingsRows
    + SavedTextRows
    + FirstStepRows
    + LabelRows
    + UiSessionRows
    + TrackerTokenRows
    + TrackerActionRows
    + TrackerStateRows
    + TrackerIngestRows
    + ForgeRows
    + Send
{
    /// Makes every write of the transaction durable and visible, all at once. A transaction whose
    /// records refer to a record of their project that does not exist commits nothing and fails
    /// with [`StoreError::Backend`].
    async fn commit(self: Box<Self>) -> StoreResult<()>;
}
