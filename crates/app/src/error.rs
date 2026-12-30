//! Why a use case refused or failed, each cause with a stable code. The refusals of one subject
//! stand in a file of their own.

mod label;
mod membership;
mod project;
mod run_orders;
mod run_pictures;
mod run_words;
mod saved_text;
mod tracker;
mod tracker_token;
mod word_pictures;

use thiserror::Error;
use time::{OffsetDateTime, UtcOffset};

use yw_domain::claim::{ClaimRefused, ForceReleaseRefused, HolderOnly, TakeoverRefused};
use yw_domain::delivery::DeliveryRefused;
use yw_domain::dependency::DependencyRefused;
use yw_domain::edit::EditCheckRefused;
use yw_domain::escalation::EscalationRefused;
use yw_domain::grant::{AskRefused, GrantRefused, RevokeRefused};
use yw_domain::handle::Handle;
use yw_domain::ids::{
    ActionId, EventId, FileId, GrantId, InvitationId, ItemId, MessageId, NoteId, RunAskId,
    RunOrderId, SessionId, SetupAskId, ThreadId,
};
use yw_domain::import::BatchRefused;
use yw_domain::item::{
    CreateRefused, ExternalRef, FileRefused, ItemError, ItemStatus, NoteRefused, ParentRefused,
    SendingKey,
};
use yw_domain::label::LabelName;
use yw_domain::member::ExternalLogin;
use yw_domain::message::{AckRefused, ImportanceLimited, RecipientsError};
use yw_domain::notify::{AddressError, ConfirmRefused};
use yw_domain::repo::RepoId;
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::run::RunKey;
use yw_domain::run::marks::MarksRefused;
use yw_domain::run::view::PictureDigest;
use yw_domain::saved_text::TextName;
use yw_domain::settings::{AreaLookupError, SettingsError};
use yw_domain::slot::{BeatRefused, SlotRefused};
use yw_domain::wide::WideScopeError;
use yw_domain::worktree::WorktreeRefused;

use crate::named::Refusal;
use crate::ports::{SealError, SimilarityError, StoreError};
use crate::public_url::PublicUrl;
use crate::token::TokenPrefix;
use crate::use_cases::SimilarCandidate;
use yw_domain::project::ProjectSlug;

pub use label::LabelRefused;
pub use membership::MembershipRefused;
pub use project::ProjectRefused;
pub use run_orders::RunOrderRefused;
pub use run_pictures::RunPictureRefused;
pub use run_words::RunWordsRefused;
pub use saved_text::SavedTextRefused;
pub use tracker::TrackerRefused;
pub use tracker_token::TrackerTokenRefused;
pub use word_pictures::WordPictureRefused;

/// What a request named that does not exist in the caller's project. A record of another project is
/// reported the same way, so the answer never confirms that it exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Missing {
    /// No such work item.
    #[error("there is no work item {0}")]
    Item(ItemId),
    /// No such note on the item asked for.
    #[error("there is no note {0} on the item")]
    Note(NoteId),
    /// No such file on the item asked for, or one the caller is not told of.
    #[error("there is no file {0} on the item")]
    File(FileId),
    /// No current run question owned by the caller.
    #[error("there is no current run question at that turn")]
    RunQuestion,
    /// No run of that key belonging to the caller.
    #[error("there is no run {0} of yours")]
    Run(RunKey),
    /// No such picture of a run, or one the caller is not told of.
    #[error("there is no picture {0} of that run")]
    RunPicture(PictureDigest),
    /// No such picture among those the caller added for the agent of a run of theirs.
    #[error("there is no picture '{0}' for the agent of that run")]
    WordPicture(SendingKey),
    /// No text of that name saved by the caller.
    #[error("you have no saved text '{0}'")]
    SavedText(TextName),
    /// No label of that name in the project.
    #[error("the project has no label '{0}'")]
    Label(LabelName),
    /// Nothing of that id the caller asked of a machine of theirs.
    #[error("there is no run order {0} of yours")]
    RunOrder(RunOrderId),
    /// Nothing of that id the caller asked of the machine of a run of theirs, or no longer.
    #[error(
        "nothing is asked under {0} of the machine of a run of yours; an ask is kept for a minute"
    )]
    RunAsk(RunAskId),
    /// Nothing of that id the caller asked of a checkout of theirs, or no longer.
    #[error(
        "nothing is asked under {0} of the setup of a machine of yours; an ask is kept for a minute"
    )]
    SetupAsk(SetupAskId),
    /// No such thread, or one the caller may not read.
    #[error("there is no thread {0}")]
    Thread(ThreadId),
    /// No such message, or one in a thread the caller may not read.
    #[error("there is no message {0}")]
    Message(MessageId),
    /// No such grant.
    #[error("there is no grant {0}")]
    Grant(GrantId),
    /// No member of that handle.
    #[error("there is no member '{0}'")]
    Member(Handle),
    /// No invitation of that id.
    #[error("there is no invitation {0}")]
    Invitation(InvitationId),
    /// No session of that id belonging to the caller.
    #[error("there is no session {0} of yours; register the session first")]
    Session(SessionId),
    /// No token of that prefix.
    #[error("there is no token starting with {0}")]
    Token(TokenPrefix),
    /// No project of that slug.
    #[error("there is no project '{0}'")]
    Project(ProjectSlug),
    /// No repository of that id or remote path.
    #[error("the project lists no repository '{0}'")]
    Repository(String),
    /// No branch of that name.
    #[error("'{0}' is not a branch")]
    Branch(String),
    /// No write to the tracker of that id in the project.
    #[error("there is no tracker action {0}")]
    Action(ActionId),
}

/// A record that would duplicate one that exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Duplicate {
    /// A project of that slug exists.
    #[error("a project '{0}' already exists")]
    Project(ProjectSlug),
    /// A member of that handle exists in the project.
    #[error("the handle '{0}' is taken in this project")]
    Handle(Handle),
    /// Another member of the project goes by that login in the outside tracker.
    #[error(
        "another member of this project goes by '{0}' in the outside tracker; a login belongs to one member"
    )]
    Login(ExternalLogin),
}

/// Why a use case refused or failed. [`AppError::code`] names each cause in a stable form; the
/// `Display` text is a sentence for the person who asked.
#[derive(Debug, Error)]
pub enum AppError {
    /// The token or browser session is unknown, malformed, revoked or expired. Every cause reads
    /// the same.
    #[error("the token is not valid; sign in again with a current token")]
    Unauthorized,
    /// The caller's role does not allow this.
    #[error("your role in this project does not allow this")]
    Forbidden,
    /// The request names something the project does not have.
    #[error(transparent)]
    NotFound(Missing),
    /// The request would duplicate a record.
    #[error(transparent)]
    Duplicate(Duplicate),
    /// The item is done or dropped.
    #[error("this work item is closed; it can no longer be claimed")]
    ItemClosed {
        /// Its status.
        status: ItemStatus,
    },
    /// A recipient is an integration, which receives no message.
    #[error("'{0}' is an integration and receives no messages")]
    NotARecipient(Handle),
    /// Only the author of a message may see whom it reached.
    #[error("only the author of a message can see who read and acknowledged it")]
    NotAuthor,
    /// The acknowledgement was refused.
    #[error(transparent)]
    Ack(#[from] AckRefused),
    /// A delivery of a message or an offer was refused.
    #[error(transparent)]
    Delivery(#[from] DeliveryRefused),
    /// The member wrote as many high or urgent messages within the hour as the project allows.
    #[error(
        "{0}; send this one as normal, or send it as {importance} after {frees}",
        importance = "high or urgent",
        frees = utc_clock(.0.frees_at)
    )]
    ImportanceLimited(#[from] ImportanceLimited),
    /// The claim was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Claim(#[from] Refusal<ClaimRefused>),
    /// An answer to a run leaves one of its questions open, or takes a choice the agent did not offer.
    #[error("each question needs one of the answers it offers, or words of your own")]
    RunAnswerIncomplete,
    /// A different answer is already queued for the run turn.
    #[error("this run turn already has a different answer")]
    RunNoteChanged,
    /// The caller's session does not match the managed run key.
    #[error("the session does not identify this run")]
    RunSessionMismatch,
    /// A machine of the caller was not asked, or was not given what was asked of it.
    #[error(transparent)]
    RunOrder(#[from] RunOrderRefused),
    /// Nothing was said to a run of the caller's, or what was said stays as it is.
    #[error(transparent)]
    RunWords(#[from] RunWordsRefused),
    /// What the caller keeps of a run of theirs stays as it is.
    #[error(transparent)]
    RunMarks(#[from] MarksRefused),
    /// A picture of a run of the caller's is not taken.
    #[error(transparent)]
    RunPicture(#[from] RunPictureRefused),
    /// A picture for what the caller says to a run of theirs is not taken, or does not go with it.
    #[error(transparent)]
    WordPicture(#[from] WordPictureRefused),
    /// A text of the caller's is not saved.
    #[error(transparent)]
    SavedText(#[from] SavedTextRefused),
    /// A label is not saved, or an item does not get the labels it was to have.
    #[error(transparent)]
    Label(#[from] LabelRefused),
    /// The claim a run was given is not the one its member saw: it was renewed or made anew since.
    #[error(
        "the claim was renewed or made anew after it was given to this run, so it stays as it is; look at the item and give it to a run again"
    )]
    RunClaimChanged,
    /// The run session has no live worktree hold for the item.
    #[error("the run needs a live managed worktree hold for this item")]
    RunWorktreeRequired,
    /// The takeover was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Takeover(#[from] Refusal<TakeoverRefused>),
    /// The release or completion was refused; the refusal carries the holder's handle.
    #[error(transparent)]
    HolderOnly(#[from] Refusal<HolderOnly>),
    /// The forced release was refused.
    #[error(transparent)]
    ForceRelease(#[from] ForceReleaseRefused),
    /// Recording a pull request on a claim was refused; the refusal carries the handle of the
    /// member in the way and the reference of their item.
    #[error(transparent)]
    Review(#[from] Refusal<ReviewRefused>),
    /// The run no longer identifies the current claim or a settled pull request of that claim.
    #[error("the run's recorded claim or pull request could not be verified")]
    RunReviewChanged,
    /// The original claim still awaits the project's report of a delivering merge.
    #[error("retry settlement after the project tracker or an authorized import reports the merge")]
    RunMergePending,
    /// Removing a pull request from a claim was refused.
    #[error(transparent)]
    DropPr(#[from] Refusal<DropRefused>),
    /// A slot request was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Slot(#[from] Refusal<SlotRefused>),
    /// A run's heartbeat found its hold gone; the refusal carries the handle of who holds it now.
    #[error(transparent)]
    Beat(#[from] Refusal<BeatRefused>),
    /// A request about a worktree of a pool was refused.
    #[error(transparent)]
    Worktree(#[from] WorktreeRefused),
    /// The grant was refused.
    #[error(transparent)]
    Grant(#[from] GrantRefused),
    /// The revocation was refused.
    #[error(transparent)]
    Revoke(#[from] RevokeRefused),
    /// Asking for a grant was refused.
    #[error(transparent)]
    AskGrant(#[from] AskRefused),
    /// The item may not be created.
    #[error(transparent)]
    Create(#[from] CreateRefused),
    /// Open items are similar to the new one, and the request does not say how it relates to
    /// these.
    #[error("{}", similar_sentence(similar.len()))]
    SimilarItems {
        /// The similar open items not answered, most similar first.
        similar: Vec<SimilarCandidate>,
    },
    /// The dependency may not be added.
    #[error(transparent)]
    Dependency(#[from] DependencyRefused),
    /// The item may not be part of the other.
    #[error(transparent)]
    Parent(#[from] ParentRefused),
    /// The note is not changed or deleted.
    #[error(transparent)]
    Note(#[from] NoteRefused),
    /// The file is not attached, not sent with a note or not removed.
    #[error(transparent)]
    File(#[from] FileRefused),
    /// A value of an item is invalid, or the change asked of it is refused.
    #[error(transparent)]
    Item(#[from] ItemError),
    /// The import batch is refused as a whole.
    #[error(transparent)]
    Batch(#[from] BatchRefused),
    /// A request named a repository the project does not list.
    #[error("this project lists no repository '{repo}'; name one it lists")]
    UnlistedRepository {
        /// The repository as the request named it.
        repo: String,
    },
    /// Two names of one repository were given two different branches.
    #[error("the repository {repo} is named twice with two different branches; name one")]
    BranchNamedTwice {
        /// The repository both names resolve to.
        repo: RepoId,
    },
    /// An area named in the request does not resolve.
    #[error(transparent)]
    Area(#[from] AreaLookupError),
    /// The wide scope asked for cannot be made.
    #[error(transparent)]
    Wide(#[from] WideScopeError),
    /// The settings document is invalid.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// The edit check cannot be answered.
    #[error(transparent)]
    EditCheck(#[from] EditCheckRefused),
    /// The message names no recipient.
    #[error(transparent)]
    Recipients(#[from] RecipientsError),
    /// The escalation was refused.
    #[error(transparent)]
    Escalation(#[from] EscalationRefused),
    /// The subject has an escalation that no arbiter has settled yet.
    #[error(
        "this is escalated already, in conversation {thread}; follow the arbiters' answer there instead of escalating again"
    )]
    AlreadyEscalated {
        /// The conversation of the escalation that stands.
        thread: ThreadId,
    },
    /// The project moved to another server: here it answers questions and takes no change.
    #[error("{}", moved_sentence(to.as_ref()))]
    ProjectMoved {
        /// The address it moved to; `None` when the move named none.
        to: Option<PublicUrl>,
    },
    /// The project is to be deleted: until then it answers questions and takes no change.
    #[error("{}", ending_sentence(*at, by.as_ref()))]
    ProjectEnds {
        /// When its time runs out.
        at: OffsetDateTime,
        /// The admin who asked for it; `None` for the operator of the service.
        by: Option<Handle>,
    },
    /// What was asked of the project itself is not done.
    #[error(transparent)]
    Project(#[from] ProjectRefused),
    /// Nobody is invited, joins, or gets another role.
    #[error(transparent)]
    Membership(#[from] MembershipRefused),
    /// An admin asked to remove themself.
    #[error("you cannot remove yourself from the project; another admin, or the operator, can")]
    SelfRemoval,
    /// A reader's cursor is behind events the retention removed: what it missed cannot be read
    /// any more.
    #[error(
        "events after this cursor were removed by the retention; read the current state again, then follow the log from event {through}"
    )]
    CursorExpired {
        /// The newest event removed.
        through: EventId,
    },
    /// The server sends on no channel of the kind asked for.
    #[error(
        "this server cannot tell you through that kind of channel; pick another, or ask its operator to set it up"
    )]
    ChannelUnavailable,
    /// The channel did not take the confirmation code sent to the address.
    #[error("yw could not reach that address; check it and set the channel again")]
    ChannelUnreachable,
    /// The address is not one of that kind of channel; the error names the rule it breaks.
    #[error(transparent)]
    ChannelAddressInvalid(#[from] AddressError),
    /// The code is wrong.
    #[error("that code is wrong; tries left: {left}")]
    ConfirmWrong {
        /// The fewest tries left on the channels waiting for a code.
        left: u32,
    },
    /// The code is no longer valid.
    #[error("that code has expired; set the channel again for a new one")]
    ConfirmExpired,
    /// The code is wrong and no try is left: the pending channel ended.
    #[error("that code is wrong and no try is left; set the channel again for a new code")]
    ConfirmExhausted,
    /// None of the caller's channels waits for a code.
    #[error("none of your channels waits for a code; set one first")]
    NothingToConfirm,
    /// A code was sent for this kind of channel less than a minute ago.
    #[error(
        "a code was sent for this channel less than a minute ago; ask for a new one after {at}",
        at = utc_time(*.retry_at)
    )]
    CodeTooSoon {
        /// When a new code may be asked for.
        retry_at: OffsetDateTime,
    },
    /// The stored settings no longer parse with the rule kinds this deployment knows.
    #[error("the service could not complete the request; an admin needs to check the settings")]
    StoredSettings(#[source] SettingsError),
    /// A member's token for the outside tracker was refused, or the server keeps none.
    #[error(transparent)]
    TrackerToken(#[from] TrackerTokenRefused),
    /// The item was not published in the tracker, or the tracker settings were not applied.
    #[error(transparent)]
    Tracker(#[from] TrackerRefused),
    /// The item's issue was opened and stored, and then the request was refused for `refusal`.
    #[error("{refusal}; the item's issue {issue} was opened all the same")]
    PublishedThenRefused {
        /// The issue.
        issue: ExternalRef,
        /// Why the request was refused.
        refusal: Box<AppError>,
    },
    /// A token could not be encrypted for the store.
    #[error("the service could not complete the request; try again")]
    TokenSeal(#[source] SealError),
    /// The store failed.
    #[error("the service could not complete the request; try again")]
    Store(#[from] StoreError),
}

impl AppError {
    /// Whether the change was refused because the project takes none: it moved to another server, or
    /// is to be deleted. A pass that meets it ends for that project: there is nothing left to do for
    /// it here, and no failure to report.
    pub const fn takes_no_changes(&self) -> bool {
        matches!(self, Self::ProjectMoved { .. } | Self::ProjectEnds { .. })
    }

    /// The cause in a stable `snake_case` form, for clients to act on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound(_) => "not_found",
            Self::Duplicate(Duplicate::Project(_)) => "project_exists",
            Self::Duplicate(Duplicate::Handle(_)) => "handle_taken",
            Self::Duplicate(Duplicate::Login(_)) => "login_taken",
            Self::ItemClosed { .. } => "item_closed",
            Self::NotARecipient(_) => "not_a_recipient",
            Self::NotAuthor => "not_author",
            Self::Ack(refused) => match refused {
                AckRefused::NotRequired => "ack_not_required",
                AckRefused::NotRecipient => "not_a_recipient",
            },
            Self::Delivery(refused) => match refused {
                DeliveryRefused::NotRecipient => "not_a_recipient",
                DeliveryRefused::OfferGone => "offer_gone",
                DeliveryRefused::Delivered { .. } => "delivered",
                DeliveryRefused::Reserved { .. } => "reserved",
            },
            Self::ImportanceLimited(_) => "importance_limited",
            Self::RunAnswerIncomplete => "run_answer_incomplete",
            Self::RunNoteChanged => "run_note_changed",
            Self::RunSessionMismatch => "run_session_mismatch",
            Self::RunWorktreeRequired => "run_worktree_required",
            Self::RunClaimChanged => "run_claim_changed",
            Self::RunOrder(refused) => refused.code(),
            Self::RunWords(refused) => refused.code(),
            Self::RunMarks(refused) => match refused {
                MarksRefused::NotOver => "run_not_over",
                MarksRefused::UnknownSession => "run_session_unknown",
            },
            Self::RunPicture(refused) => refused.code(),
            Self::WordPicture(refused) => refused.code(),
            Self::SavedText(refused) => refused.code(),
            Self::Label(refused) => refused.code(),
            Self::Claim(refused) => match refused.reason {
                ClaimRefused::RunConflict => "run_claim_conflict",
                ClaimRefused::HeldBy { .. } => "held",
                ClaimRefused::Stale { .. } => "stale",
                ClaimRefused::AreaHeld { .. } | ClaimRefused::AreaWaited { .. } => "area_held",
                ClaimRefused::KindFixed { .. } => "kind_fixed",
                ClaimRefused::UnknownArea { .. } => "unknown_area",
                ClaimRefused::WideOverlap { .. } => "wide_overlap",
                ClaimRefused::WideAndHeld { .. } => "wide_and_held",
            },
            Self::Takeover(refused) => match refused.reason {
                TakeoverRefused::NothingToTake => "nothing_to_take",
                TakeoverRefused::OwnClaim => "own_claim",
                TakeoverRefused::NotStale { .. } => "not_stale",
                TakeoverRefused::AreaHeld { .. } | TakeoverRefused::AreaWaited { .. } => {
                    "area_held"
                }
                TakeoverRefused::UnknownArea { .. } => "unknown_area",
                TakeoverRefused::WideOverlap { .. } => "wide_overlap",
                TakeoverRefused::WideAndHeld { .. } => "wide_and_held",
            },
            Self::HolderOnly(refused) => match refused.reason {
                HolderOnly::NoClaim => "no_claim",
                HolderOnly::NotHolder { .. } => "not_holder",
            },
            Self::ForceRelease(refused) => match refused {
                ForceReleaseRefused::NotAdmin => "forbidden",
                ForceReleaseRefused::NoClaim => "no_claim",
            },
            Self::Review(refused) => match &refused.reason {
                ReviewRefused::HolderOnly(HolderOnly::NoClaim) => "no_claim",
                ReviewRefused::HolderOnly(HolderOnly::NotHolder { .. }) => "not_holder",
                ReviewRefused::Stale => "claim_stale",
                ReviewRefused::RecordedElsewhere { .. } => "pr_recorded",
                ReviewRefused::UnknownRepository { .. } => "unlisted_repository",
            },
            Self::RunReviewChanged => "run_review_changed",
            Self::RunMergePending => "run_merge_pending",
            Self::DropPr(refused) => match &refused.reason {
                DropRefused::HolderOnly(HolderOnly::NoClaim) => "no_claim",
                DropRefused::HolderOnly(HolderOnly::NotHolder { .. }) => "not_holder",
                DropRefused::NotRecorded { .. } => "pr_not_recorded",
            },
            Self::Slot(refused) => match refused.reason {
                SlotRefused::UnknownSlot { .. } => "unknown_slot",
                SlotRefused::HoldsOther { .. } => "holds_other_slot",
                SlotRefused::NotHeld => "slot_not_held",
                SlotRefused::NotHolder { .. } => "not_holder",
                SlotRefused::RunEnded => "run_ended",
                SlotRefused::NotWaiting => "not_waiting",
                SlotRefused::OwnHold => "own_hold",
                SlotRefused::NotStalled { .. } => "not_stalled",
            },
            Self::Beat(refused) => match refused.reason {
                BeatRefused::TakenOver { .. } => "taken_over",
                BeatRefused::Ended => "run_ended",
            },
            Self::Worktree(refused) => match refused {
                WorktreeRefused::NoNames | WorktreeRefused::NamedTwice { .. } => {
                    "worktree_names_invalid"
                }
                WorktreeRefused::NotHeld => "worktree_not_held",
            },
            Self::Grant(refused) => match refused {
                GrantRefused::SelfGrant => "self_grant",
                GrantRefused::UnknownArea { .. } => "unknown_area",
                GrantRefused::NotHolder { .. } => "not_holder",
                GrantRefused::GranteeHasNoClaim => "grantee_has_no_claim",
            },
            Self::Revoke(RevokeRefused::NotGrantor) => "not_grantor",
            Self::AskGrant(AskRefused::NoLiveClaim) => "grantee_has_no_claim",
            Self::Create(CreateRefused::UnlistedRepository { .. })
            | Self::UnlistedRepository { .. } => "unlisted_repository",
            Self::Create(CreateRefused::RepositoryDiffers { .. }) => "repository_differs_from_ref",
            Self::SimilarItems { .. } => "similar_items_need_answers",
            Self::BranchNamedTwice { .. } => "invalid_request",
            Self::Dependency(refused) => match refused {
                DependencyRefused::SelfDependency => "self_dependency",
                DependencyRefused::Cycle => "dependency_cycle",
            },
            Self::Parent(refused) => match refused {
                ParentRefused::Itself => "own_parent",
                ParentRefused::Cycle => "parent_cycle",
            },
            Self::Note(refused) => match refused {
                NoteRefused::NotYours => "forbidden",
                NoteRefused::Stays(_) => "note_stays",
                NoteRefused::EditedMeanwhile => "note_edited_meanwhile",
            },
            Self::File(refused) => match refused {
                FileRefused::Empty | FileRefused::KeyTaken => "invalid_request",
                FileRefused::TooLarge => "file_too_large",
                FileRefused::TooMany { .. } | FileRefused::TooManyOnNote => "too_many_files",
                FileRefused::Gone { .. } => "file_gone",
                FileRefused::Full { .. } => "files_full",
                FileRefused::NotYours => "forbidden",
            },
            Self::Item(refused) => refused.code(),
            Self::Batch(refused) => match refused {
                BatchRefused::TooMany { .. } => "batch_too_large",
                BatchRefused::CompleteWithoutSource => "invalid_batch",
                BatchRefused::Duplicate { .. } => "duplicate_ref",
            },
            Self::Wide(WideScopeError::NoAreas) => "invalid_wide",
            Self::Area(refused) => match refused {
                AreaLookupError::Malformed { .. } => "invalid_area",
                AreaLookupError::NotFound { .. } => "unknown_area",
                AreaLookupError::Ambiguous { .. } => "ambiguous_area",
            },
            Self::Settings(_) => "invalid_settings",
            Self::EditCheck(EditCheckRefused::UnknownRepo { .. }) => "unknown_repo",
            Self::Recipients(RecipientsError::Empty) => "no_recipients",
            Self::Escalation(EscalationRefused::NoArbiters) => "no_arbiters",
            Self::AlreadyEscalated { .. } => "already_escalated",
            Self::ProjectMoved { .. } => "project_moved",
            Self::ProjectEnds { .. } => "project_ends",
            Self::Project(refused) => refused.code(),
            Self::Membership(refused) => refused.code(),
            Self::SelfRemoval => "self_removal",
            Self::CursorExpired { .. } => "cursor_expired",
            Self::ChannelUnavailable => "channel_unavailable",
            Self::ChannelUnreachable => "channel_unreachable",
            Self::ChannelAddressInvalid(_) => "channel_address_invalid",
            Self::ConfirmWrong { .. } => "confirm_wrong",
            Self::ConfirmExpired => "confirm_expired",
            Self::ConfirmExhausted => "confirm_exhausted",
            Self::NothingToConfirm => "nothing_to_confirm",
            Self::CodeTooSoon { .. } => "code_too_soon",
            Self::TrackerToken(refused) => refused.code(),
            Self::Tracker(refused) => refused.code(),
            Self::PublishedThenRefused { refusal, .. } => refusal.code(),
            Self::Store(StoreError::Busy) => "store_busy",
            Self::StoredSettings(_)
            | Self::TokenSeal(_)
            | Self::Store(
                StoreError::Duplicate | StoreError::Corrupt { .. } | StoreError::Backend(_),
            ) => "internal",
        }
    }
}

impl From<ConfirmRefused> for AppError {
    fn from(refused: ConfirmRefused) -> Self {
        match refused {
            ConfirmRefused::Expired => Self::ConfirmExpired,
            ConfirmRefused::Exhausted => Self::ConfirmExhausted,
            ConfirmRefused::Wrong { left } => Self::ConfirmWrong { left },
        }
    }
}

/// A moment to the minute as a person reads it: `2026-03-09 14:40 UTC`.
pub(crate) fn utc_minute(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{} {:02}:{:02} UTC", at.date(), at.hour(), at.minute())
}

/// A time to the second as a sentence names it: `14:05:09 UTC`.
pub(crate) fn utc_time(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{:02}:{:02}:{:02} UTC", at.hour(), at.minute(), at.second())
}

/// A time as a sentence names it: `14:05 UTC`.
fn utc_clock(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{:02}:{:02} UTC", at.hour(), at.minute())
}

impl From<SimilarityError> for AppError {
    fn from(error: SimilarityError) -> Self {
        match error {
            SimilarityError::Store(error) => Self::Store(error),
        }
    }
}

/// The sentence of a change refused because the project moved, to this address when one is known.
fn moved_sentence(to: Option<&PublicUrl>) -> String {
    match to {
        Some(to) => {
            format!("this project moved to {to}; here it can only be read, so work on it there")
        }
        None => "this project moved to another server; here it can only be read, so ask its admin for the new address".to_owned(),
    }
}

/// The sentence of a change refused because the project is to be deleted `at` a time, as `by` asked.
fn ending_sentence(at: OffsetDateTime, by: Option<&Handle>) -> String {
    let who = by.map_or("the operator of this server", Handle::as_str);
    format!(
        "this project is to be deleted: {who} asked for it, and it is erased on {}; until then it can only be read, and an admin can still keep it",
        utc_minute(at)
    )
}

/// The sentence of a creation refused until `count` similar open items are answered.
fn similar_sentence(count: usize) -> String {
    let items = if count == 1 {
        "1 open item looks like this one".to_owned()
    } else {
        format!("{count} open items look like this one")
    };
    format!(
        "{items}; say how the new work relates to each (same, follow_up, sibling, twin or differs) and send it again"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_importance_limit_says_when_it_frees_up() {
        let frees_at = OffsetDateTime::UNIX_EPOCH
            + time::Duration::hours(10)
            + time::Duration::seconds(42 * 60 + 7);
        let error = AppError::from(ImportanceLimited {
            limit: 10,
            frees_at,
        });
        assert_eq!(error.code(), "importance_limited");
        assert_eq!(
            error.to_string(),
            "you sent 10 high or urgent messages within the last hour, as many as this project allows; send this one as normal, or send it as high or urgent after 10:42 UTC"
        );
    }

    #[test]
    fn a_store_failure_tells_nothing_of_its_cause() {
        let error = AppError::Store(StoreError::Corrupt {
            what: "claims row 7: areas column".to_owned(),
        });
        assert_eq!(error.code(), "internal");
        assert!(!error.to_string().contains("claims row"));
    }

    #[test]
    fn a_worktree_refusal_has_a_code_of_its_own() {
        let name = yw_domain::worktree::WorktreeName::parse("worktree1").unwrap();
        let cases = [
            (WorktreeRefused::NoNames, "worktree_names_invalid"),
            (
                WorktreeRefused::NamedTwice { worktree: name },
                "worktree_names_invalid",
            ),
            (WorktreeRefused::NotHeld, "worktree_not_held"),
        ];
        for (refused, code) in cases {
            assert_eq!(AppError::from(refused).code(), code);
        }
        assert_eq!(
            AppError::from(WorktreeRefused::NotHeld).to_string(),
            "that worktree is not held"
        );
    }

    #[test]
    fn unauthorized_reads_the_same_for_every_cause() {
        assert_eq!(AppError::Unauthorized.code(), "unauthorized");
        assert_eq!(
            AppError::Unauthorized.to_string(),
            "the token is not valid; sign in again with a current token"
        );
    }
}
