//! The requests the client sends and the answers it reads, typed after the server's JSON. Every
//! answer is parsed into these types before anything else sees it: a value that breaks a rule of
//! its domain type fails the parse, and the call reports an answer it does not understand.

use serde::Serialize;

pub use crate::client::{Followed, ItemsTable, PackedPack};

mod claims;
mod code;
mod documents;
mod edit_check;
mod escalations;
mod events;
mod feedback;
mod files;
mod grants;
mod history;
mod invitations;
mod item_changes;
mod item_context;
mod items;
mod knowledge;
mod labels;
mod members;
mod news;
mod notes;
mod notify;
mod project;
mod proposals;
mod run_orders;
mod run_words;
mod runs;
mod sessions;
mod sign_in_tickets;
mod slots;
mod status;
mod threads;
mod tracker;
mod worktrees;

pub use claims::{
    Announcement, BranchSource, Claim, ClaimKind, ClaimOutcome, ClaimRequest, Claimed,
    DropPrRequest, Ended, EvidenceGiven, EvidenceRequest, Finished, HandedOver, HeldItem, Hold,
    InsideWide, NarrowRequest, Narrowed, OwnedClaim, PassBackRequest, PassedClaim, PendingArea,
    PendingNote, ReviewInfo, ReviewRequest, Reviewed, TakeOnRequest, TakeOverRequest, TakenOver,
    WideArea, WideAreaState, WideClaim, WideRequest, WideScope, WorkState,
};
pub use code::{
    BeforeBranch, BranchGround, BranchImpact, CodeCatalogue, CodeMove, CodePublication,
    CodeRepository, CodeTarget, DefaultBranch, ExploreCode, GoBackRequest, ImpactOfBranch,
    MissingBase, PublishState, RelatedBranch, RelatedWork, SharedGround, SharedPlace, TeamAnswer,
    TypeInCode,
};
pub use documents::{
    ChangeOutcome, Conflict, Conflicts, DocumentChange, DocumentFacts, DocumentHistory,
    DocumentInVersion, DocumentList, DocumentName, DocumentPlace, DocumentRestored, DocumentsQuery,
    EditNote, EraseVersions, KnownDocument, KnownVersion, ListedConflict, MoveDocument,
    NamedParagraph, Naming, NoteEdit, NoteParagraph, NoteParagraphs, OrNewer, RemoveDocument,
    RestoreDocument, SettleConflict, VersionsErased, WriteDocument, WrittenBy,
};
pub use edit_check::{
    EditCheck, EditCheckRequest, HeldReason, InWorktree, OnBranch, PathVerdict, RuleKind, Toucher,
    Verdict,
};
pub use escalations::{Escalated, EscalationRequest, EscalationSent, OpenEscalation};
pub use events::{Event, EventPage};
pub use feedback::{FeedbackAbout, FeedbackGiven, FeedbackRequest};
pub use files::{Attached, FileRemoved, ItemFile, ItemFiles, NewFile};
pub use grants::{
    AskOutcome, Grant, GrantAsk, GrantAskRequest, GrantAsked, GrantRequest, Granted, Revoked,
    decided_by,
};
pub use history::{HistoryEvent, NewerEvent};
pub use invitations::{
    Invitation, InvitationMail, InvitationState, InvitationWithdrawn, Invitations, Invited,
    NewInvitation, NotMailed,
};
pub use item_changes::{
    Dropped, EditRequest, Edited, EditedFields, History, HoldRecorded, HoldRequest, HoldUntil,
    Lifted, LinkRequest, Linked, MadeNote, MoveRequest, Moved, NoteRequest, Noted, QaRecorded,
    QaRequest, ReasonRequest, StageRequest, Staged, UnlinkRequest, Unlinked,
};
pub use item_context::{
    ItemContext, ItemDetail, ItemEvidence, ItemFootprint, ItemHold, ItemLink, ItemNote,
    ItemPullRequest, ItemQa, RelatedItem, SubtaskCount,
};
pub use items::{
    AddDependency, CreateOutcome, CreatedItem, DependencyChange, ExcludedItem, FoundItem, Issue,
    IssuePending, Item, ItemFilter, ItemName, Items, ItemsPage, ItemsQuery, ListedItem, NewItem,
    NotReady, PublishOutcome, Published, ReadyItem, ReadyList, SearchFound, SearchRequest,
    SimilarAnswerRequest, SimilarClosed,
};
pub use knowledge::{
    FoundNote, FoundNotes, NotesSearch, RelatedDocument, RelatedDocuments, SearchCoverage,
};
pub use labels::{LabelDeleted, Labels, ProjectLabel, SaveLabelRequest};
pub use members::{
    ChangeRole, Enrolled, LeftSlots, Member, MemberRemoved, NewMember, RoleChanged, TokenInfo,
    TokenRevoked,
};
pub use news::{Following, News, NewsEntry};
pub use notes::{ChangeNoteRequest, ChangedNote, ItemReaction, NoteRemoved, Reacted};
pub use notify::{
    ConfirmAnswer, ConfirmChannel, NotifyChannel, NotifyChannels, SetChannel, SetChannelAnswer,
};
pub use project::{
    ChangeLook, KeptProject, Look, MadeProject, Me, NewProject, ProjectClosed, ProjectRef, RepoRef,
    SettingsApplied, Versions,
};
pub use proposals::{
    CandidateProposal, CandidateProposals, DecidedProposal, DoneBy, FactRecorded, LeadRequest,
    ListedProposal, LiveVersion, Overtaken, ProposalStage, PublicationLeader, RecordFactRequest,
    ShownProposal,
};
pub use run_orders::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, GivenSetupAsk, ListenRequest, RunOrderWork,
    RunOrdersGiven, TakeRunOrder,
};
pub use run_words::NewRunWords;
pub use runs::{
    RunNoteKind, RunQuestion, RunQuestions, RunReportTaken, RunReviewAcknowledged, RunReviewEnd,
    RunReviewIdentity, RunReviewRequest, RunSettled, RunSettlementRequest, RunStepsTaken,
};
pub use sessions::{Heartbeat, RegisterSession, Session};
pub use sign_in_tickets::SignInTicket;
pub use slots::{
    ForceReleaseSlotRequest, HoldMode, PendingOffer, ReleaseSlotRequest, Slot, SlotAnswer,
    SlotForced, SlotHold, SlotOffer, SlotReleased, SlotTakenOver, SlotWaiter, Slots, TakeOutcome,
    TakeOverSlotRequest, TakeSlotRequest, Took,
};
pub use status::{OverlapInfo, OverlapParty, Status};
pub use threads::{
    AckRecord, Acked, Deliverable, Delivered, DeliveryRecord, Inbox, InboxRequest, MarkedRead,
    Message, MessageStatus, NoSessionAtWork, PostMessage, Posted, ReadTogether, RecipientAck,
    RecipientStatus, Recipients, StartThread, Started, Thread, ThreadDeleted, ThreadDetail,
    ThreadSummary, Threads, Unacked, UnreadConversations,
};
pub(crate) use threads::{ReadTogetherBody, StartThreadBody};
pub use tracker::{
    PausedToken, TokenWrites, TrackerAction, TrackerActionAnswer, TrackerActionItem,
    TrackerActionTarget, TrackerCommentRequest, TrackerLabelRequest, TrackerPass, TrackerPassStop,
    TrackerSecret, TrackerStatus, TrackerStatusAnswer, TrackerTokenAnswer, TrackerTokenCleared,
    TrackerTokenLine, TrackerTokenStatus, TrackerTokens, WrittenStatus,
};
pub use worktrees::{
    BeatWorktreesRequest, BeatenWorktree, BoardWorktreeHold, ForceReleaseWorktreeRequest,
    OwnWorktreeHold, OwnWorktreePool, ReleaseWorktreeRequest, SessionEnded, TakeWorktreeRequest,
    TookWorktree, WorktreeBeat, WorktreeForced, WorktreeOutcome, WorktreeRelease, WorktreeReleased,
    Worktrees, WorktreesBeaten,
};

/// How many entries a page holds when the caller names no number.
pub const PAGE_SIZE: usize = 20;

/// Which page of a list to read: `limit` entries ([`PAGE_SIZE`] when `None`) after `cursor` (from
/// the start when `None`). The limit is always sent, so the server answers a page whatever
/// version it takes the client for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PageRequest {
    /// How many entries the page holds, 1 to 100.
    #[serde(serialize_with = "page_size")]
    pub limit: Option<usize>,
    /// The cursor the page before gave.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// A page's limit as it is sent: the one asked for, else [`PAGE_SIZE`].
fn page_size<S: serde::Serializer>(limit: &Option<usize>, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_u64(u64::try_from(limit.unwrap_or(PAGE_SIZE)).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_value_that_breaks_its_rule_fails_the_parse() {
        let bad_handle = serde_json::from_value::<Hold>(json!({
            "area": "api:billing", "holder": "Not A Handle", "item": 1
        }));
        assert!(bad_handle.is_err());
        let bad_path = serde_json::from_value::<PathVerdict>(json!({
            "repo": "api", "path": "../escape", "verdict": "allowed"
        }));
        assert!(bad_path.is_err());
    }
}
