//! The use cases, one per module, and the collection a composition root builds once.

mod ack;
mod acks;
mod add_dependency;
mod add_note;
mod answered_items;
mod apply_fact;
mod apply_settings;
mod ask_grant;
mod attach_file;
mod authenticate;
mod change_note;
mod change_project;
mod change_role;
mod claim_ending;
mod claim_footprints;
mod claim_item;
mod claim_notice;
mod claim_passing;
mod close_ui_session;
mod complete;
mod create_item;
mod create_member;
mod delete_thread;
mod deliver;
mod documents;
mod drop_item;
mod edit_check;
mod edit_item;
mod end_project;
mod ending_facts;
mod enrolment;
mod erase_ended;
mod escalate;
mod export_items;
mod export_project;
mod first_steps;
mod follow_events;
mod follow_item;
mod force_release;
mod get_item;
mod give_evidence;
mod give_feedback;
mod grant;
mod grant_endings;
mod handover;
mod heartbeat;
mod hold_item;
mod import_project;
mod inbox;
mod init_project;
mod invitations;
mod item_context;
mod item_history;
mod item_reports;
mod join_project;
mod labels;
mod link_items;
mod list_claims;
mod list_completed;
mod list_events;
mod list_files;
mod list_items;
mod list_members;
mod list_runs;
mod list_threads;
mod lookups;
mod mail_of_member;
mod mark_read;
mod mark_read_together;
mod me;
mod member_holdings;
mod move_item;
mod new_project;
mod news;
mod no_session;
mod notify;
mod on_behalf;
mod open_file;
mod open_queue;
mod open_ui_session;
mod operate_project;
mod post_message;
mod proposals;
mod prune;
mod publish_item;
mod qa_outcomes;
mod radar;
mod react_to_note;
mod read_stats;
mod read_thread;
mod readable;
mod reader_pass;
mod ready;
mod register_session;
mod release;
mod remove_dependency;
mod remove_file;
mod remove_member;
mod remove_note;
mod reopen_project;
mod report_pr_state;
mod reported_runs;
mod resolve_ui_session;
mod review;
mod revoke_grant;
mod revoke_token;
mod rotate_token;
mod run_asking;
mod run_changes;
mod run_claim;
mod run_listeners;
mod run_marking;
mod run_orders;
mod run_pictures;
mod run_questions;
mod run_reviewers;
mod run_setups;
mod run_start;
mod run_steps;
mod run_words;
mod saved_texts;
mod sent_status;
mod set_stage;
mod sign_in_by_mail;
mod sign_in_tickets;
mod signed_in;
mod slots;
mod start_thread;
mod status;
mod subtasks;
mod take_over;
mod tell_qa;
mod tick_claims;
mod tick_grants;
mod tick_overlaps;
mod tracker_actions;
mod tracker_comment;
mod tracker_forge;
mod tracker_ingest;
mod tracker_label;
mod tracker_tokens;
mod tracker_worker;
mod unacked;
mod unlink_items;
mod upsert_items;
mod what_follows;
mod wide_asks;
mod word_pictures;
mod worktrees;
mod writing;

#[cfg(test)]
mod answered_items_tests;
#[cfg(test)]
mod closed_mid_pass_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod run_orders_tests;
#[cfg(test)]
mod run_pictures_tests;
#[cfg(test)]
mod run_words_tests;
#[cfg(test)]
mod sending_tests;
#[cfg(test)]
mod tell_qa_tests;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod word_pictures_tests;

pub use crate::publishing::IssueState;
pub use ack::{AckMessage, Acknowledged};
pub use add_dependency::{AddDependency, DependencyChange, DependencyInput};
pub use add_note::{AddNote, AddNoteInput, InvalidRunNote, NoteMade, RunNote, RunNoteKind};
pub use answered_items::{AnsweredItem, AnsweredItems};
pub use apply_fact::{ApplyFact, DeploymentFact, FactApplied};
pub use apply_settings::{AppliedSettings, ApplySettings};
pub use ask_grant::{AskGrant, AskGrantInput, AskGrantResult, GrantAsked, GrantedByDibs};
pub use attach_file::{AttachFile, AttachFileInput, FileMade};
pub use authenticate::Authenticate;
pub use change_note::{ChangeNote, ChangeNoteInput, ChangedNote};
pub use change_project::{ChangeProject, ChangeProjectInput};
pub use change_role::{ChangeRole, ChangeRoleInput, ChangedRole};
pub use claim_item::{
    ClaimItem, ClaimItemInput, ClaimMade, MOST_SIMILAR_CLOSED, PendingNote, SimilarClosed,
    WideInput, WideNote,
};
pub use claim_passing::{ClaimPassing, PassBackInput, PassedClaim, TakeOnInput};
pub use close_ui_session::CloseUiSession;
pub use complete::{Complete, CompleteInput};
pub use create_item::{
    Answered, CreateItem, CreateItemInput, CreateOutcome, CreatedItem, MOST_ASKED,
    SimilarCandidate, SimilarityCheck,
};
pub use create_member::{CreateMember, CreateMemberInput, CreatedMember};
pub use delete_thread::{DeleteThread, DeletedThread};
pub use deliver::{ClaimDelivery, DeliveryAsk};
pub use documents::{
    ChangeOutcome, ConfirmStatement, ConfirmStatementInput, Confirmed, DocumentAsOf,
    DocumentChange, DocumentFacts, DocumentHistory, DocumentParagraphs, DocumentPlace,
    EditDocument, EditDocumentInput, EraseDocumentTexts, EraseDocumentTextsInput, ErasedTexts,
    GatherLiveDocuments, Held, Joined, KeepKnownAddresses, KnowledgeReader, LinksLookedAt,
    ListStatementChecks, LiveDocument, LiveLook, LivePerson, LiveRefused, LiveTickets, LiveWriting,
    MadeFrom, MoveDocument, MoveDocumentInput, Naming, NoteAt, OfferedAddress, OpenKnowledge,
    PlaceAsked, Portion, PutChecksInForce, ReadDocuments, RejoinBase, RejoinDocument,
    RejoinDocumentInput, RemoveDocument, RemoveDocumentInput, RestoreDocument,
    RestoreDocumentInput, RestoredDocument, RewriteDocumentLinks, SeenAddress, SettleConflictInput,
    SettleDocumentConflict, ShownAddress, ShownCheck, Signature, SignedConflict, SignedVersion,
    StatementChecks, Surroundings, WriteDocument, WriteDocumentInput, WriteLive,
};
pub use drop_item::{DropItem, DropItemInput, DroppedItem};
pub use edit_check::{EditCheck, EditCheckInput, EditVerdicts};
pub use edit_item::{EditItem, EditItemInput, EditedItem};
pub use end_project::EndProject;
pub use ending_facts::{AtStake, EndingFacts};
pub use enrolment::NewMember;
pub use erase_ended::EraseEnded;
pub use escalate::{Escalate, EscalateInput, Escalation, OpenEscalation};
pub use export_items::{ExportItems, ExportedItem, ItemsExport, ItemsPart};
pub use export_project::{ExportError, ExportProject, Exported};
pub use first_steps::{FirstSteps, WayToFirstRun};
pub use follow_events::{FollowEvents, FollowPage, FollowedEvent};
pub use follow_item::FollowItem;
pub use force_release::ForceRelease;
pub use get_item::{GetItem, ItemView};
pub use give_evidence::{EvidenceTaken, GiveEvidence, GiveEvidenceInput};
pub use give_feedback::{FeedbackAbout, FeedbackInput, GiveFeedback};
pub use grant::{Grant, GrantInput, GrantResult};
pub use handover::{
    HandedOver, HandoverSweep, NarrowClaim, NarrowClaimInput, NarrowedClaim, TickHandovers,
};
pub use heartbeat::{Heartbeat, HeartbeatOutcome};
pub use hold_item::{
    HoldAsk, HoldItem, HoldItemInput, HoldMade, LiftHold, LiftHoldInput, LiftedHold,
    RunQuestionHold,
};
pub use import_project::{ImportError, ImportProject, Imported, TokensDropped};
pub use inbox::{
    DELIVERABLE_FOR, DeliverableMessage, Inbox, InboxQuery, InboxView, MAX_DELIVERABLE,
    MAX_GRANT_ASKS, PendingGrantAsk, PendingOffer, UnreadConversations,
};
pub use init_project::{InitProject, InitProjectInput, InitializedProject};
pub use invitations::{
    Invitations, InviteInput, Inviter, MadeInvitation, Mailing, NotMailed, UnsentMail,
};
pub use item_context::{
    Blocker, EVIDENCE_HEAD, EvidenceExcerpt, GetItemContext, ItemContext, ItemContextInput,
    NamedNote,
};
pub use item_history::{HistoryPage, ItemHistory};
pub use item_reports::{ItemReport, ItemReports};
pub use join_project::{JoinInput, JoinProject, ShownInvitation};
pub use labels::{Labelling, Labels};
pub use link_items::{LinkItems, LinkItemsInput, LinkMade};
pub use list_claims::ListClaims;
pub use list_completed::{CompletedItem, ListCompleted, MAX_COMPLETED};
pub use list_events::{EventCursor, EventPage, ListEvents, MAX_PAGE};
pub use list_files::{FilesListed, ListFiles};
pub use list_items::{ItemListQuery, ItemQuery, ItemsPage, ListItems, ListedItem};
pub use list_members::ListMembers;
pub use list_runs::{ListRuns, ListedRun, ListedRuns};
pub use list_threads::ListThreads;
pub use mail_of_member::{MailOfMember, MemberMail};
pub use mark_read::MarkRead;
pub use mark_read_together::{MarkReadTogether, ReadTogether};
pub use me::{Me, MeView};
pub use member_holdings::{Holdings, MemberHoldings};
pub use move_item::{MoveItem, MoveItemInput, MoveTo, MovedItem};
pub use new_project::{NewProject, NewProjectInput, NewProjects};
pub use news::{MOST_COUNTED, MOST_LISTED, News, NewsEntry, NewsList, UnreadNews};
pub use no_session::{AT_WORK_WITHIN, NoSessionAtWork};
pub use notify::{
    CODE_RESEND_AFTER, ChannelSet, ChannelStanding, ChannelView, ConfirmedChannel, GROUPS_PER_PASS,
    LinkReport, ManageChannels, NotifySweep, SendNotifications, SendReport, TakeChannelLinks,
    TickNotifications,
};
pub use open_file::OpenFile;
pub use open_ui_session::{OpenUiSession, OpenedUiSession, UI_SESSION_LIFETIME};
pub use operate_project::OperateProject;
pub use post_message::{PostMessage, PostMessageInput, PostedMessage};
pub use proposals::{
    DecidedProposal, Leads, ListedProposal, MOST_PROPOSALS_LISTED, NamedProposal,
    OverviewedProposal, Proposals, ProposalsGlance, ProposalsOverview, ShownProposal,
    WaitingProposal,
};
pub use prune::{NOTIFICATIONS_KEPT, Prune, PruneReport};
pub use publish_item::{PublishItem, PublishOutcome, PublishedItem};
pub use qa_outcomes::{NamedQaOutcome, QaOutcomes};
pub use radar::{
    FootprintInput, FootprintRecorded, FromCheckout, NamedOverlap, OnBranch, RecordFootprint,
};
pub use react_to_note::{ReactToNote, ReactToNoteInput};
pub use read_stats::{MAX_STATS_EVENTS, ReadStats, StatsView};
pub use read_thread::{ReadThread, RecipientAck, ThreadView};
pub use reader_pass::PassesReport;
pub use ready::{ExcludedEntry, NamedNotReady, Ready, ReadyEntry, ReadyPage, ReadyView};
pub use register_session::{RegisterSession, RegisterSessionInput};
pub use release::Release;
pub use remove_dependency::RemoveDependency;
pub use remove_file::RemoveFile;
pub use remove_member::{RemoveMember, RemovedMember};
pub use remove_note::RemoveNote;
pub use reopen_project::{ReopenError, ReopenProject};
pub use report_pr_state::{PrStateReport, ReportPrState};
pub use reported_runs::{MarkedRun, NamedRun, ReportedRuns, RunTaken};
pub use resolve_ui_session::ResolveUiSession;
pub use review::{
    AfterPr, DropPr, DropPrInput, PrReport, PrStatusQuery, PrStatusView, ReadPrStatus,
    RecordRunReview, ReportPr, ReportedEnd, ReviewClaim, ReviewClaims, ReviewedClaim, RunReview,
    SettleRunReview, SettledClaim, StartReview, StartReviewInput, VerifiedEnd,
};
pub use revoke_grant::RevokeGrant;
pub use revoke_token::RevokeToken;
pub use rotate_token::{RotateToken, RotatedToken};
pub use run_asking::RunAsking;
pub use run_changes::RunChangesKept;
pub use run_listeners::{ListenInput, ListenerOrders, RunListeners};
pub use run_marking::RunMarking;
pub use run_orders::{RunControl, RunOrderAsk, RunOrders, ShownOrder};
pub use run_pictures::{PictureAnnounced, RunPictures};
pub use run_questions::{QuestionChannel, RunAnswer, RunQuestion, RunQuestions};
pub use run_reviewers::{ReviewersSaid, RunReviewers};
pub use run_setups::RunSetups;
pub use run_steps::{RunFeed, RunSteps, StepsTaken};
pub use run_words::{RunWordsKept, Saying};
pub use saved_texts::SavedTexts;
pub use sent_status::{RecipientStatus, SentStatus, SentStatusView};
pub use set_stage::{SetStage, SetStageInput, StageSet};
pub use sign_in_by_mail::SignInByMail;
pub use sign_in_tickets::{
    Chosen, IssuedTicket, LetIn, LinkSource, SignInTickets, TICKET_LIFETIME,
};
pub use signed_in::SignedIn;
pub use slots::{
    EndedHold, ForceReleaseSlot, ForceReleaseSlotInput, ForcedHold, HoldMode, LeaveSlotQueue,
    NamedHold, NamedOffer, NamedWaiter, ReleaseSlot, ReleaseSlotInput, RunFinishedInput, SlotLine,
    SlotRunBeat, SlotRunFinished, Slots, SweepReport, TakeOverSlot, TakeOverSlotInput, TakeSlot,
    TakeSlotInput, TakenOverSlot, TickSlots, TookKind, TookSlot,
};
pub use start_thread::{Addressees, StartThread, StartThreadInput, StartedThread};
pub use status::{AreaHold, HeldItem, Status, StatusView, WideAreaStanding, WideClaimStatus};
pub use subtasks::{SubtaskOverview, Subtasks};
pub use take_over::{TakeOver, TakeOverInput, TakenOverClaim};
pub use tell_qa::{QaRecorded, TellQa, TellQaInput};
pub use tick_claims::{ClaimSweep, TickClaims};
pub use tick_grants::{GrantSweep, TickGrants};
pub use tick_overlaps::{OverlapSweep, TickOverlaps};
pub use tracker_actions::{
    ActionLine, CancelTrackerAction, LabelFiling, PassEnded, RetryTrackerAction, TrackerStatus,
    TrackerStatusReport, queue_issue_label,
};
pub use tracker_comment::{FileTrackerComment, FiledComment, TrackerCommentInput};
pub use tracker_forge::TrackerForgePass;
pub use tracker_ingest::TrackerIngestPass;
pub use tracker_label::{FileTrackerLabel, FiledLabel, TrackerLabelInput};
pub use tracker_tokens::{
    ClearTrackerToken, ListTrackerTokens, ReadTrackerToken, SetTrackerToken, StoredCredentials,
    TokenLine, TokenState, TokenStatus,
};
pub use tracker_worker::{TrackerWorker, WorkerReport};
pub use unacked::{Unacked, UnackedMessage};
pub use unlink_items::{UnlinkItems, UnlinkItemsInput};
pub use upsert_items::{UpsertItems, UpsertReport};
pub use wide_asks::Announced;
pub use word_pictures::{NewWordPicture, WordPictureMade, WordPicturesKept};
pub use worktrees::{
    BeatWorktrees, BeatWorktreesInput, BoardHold, EndSession, ForceReleaseWorktree,
    ForceReleaseWorktreeInput, ForcedWorktrees, HeldWorktree, OwnPool, ReleaseWorktree,
    ReleaseWorktreeInput, TakeWorktree, TakeWorktreeInput, TickWorktrees, TookWorktree,
    WorktreeBeatInput, WorktreeRelease, WorktreeSweepReport, Worktrees, WorktreesView,
};

use std::sync::Arc;

use crate::asks::{RunAsks, SetupAsks};
use crate::dependencies::Dependencies;

/// Every use case a server runs, built once from the same dependencies. [`ExportProject`],
/// [`ImportProject`] and [`ReopenProject`] are the operator's commands' own: each is built there
/// from the ports it needs.
pub struct UseCases {
    /// See [`Authenticate`].
    pub authenticate: Authenticate,
    /// See [`Me`].
    pub me: Me,
    /// See [`FirstSteps`].
    pub first_steps: FirstSteps,
    /// See [`ListMembers`].
    pub list_members: ListMembers,
    /// See [`RegisterSession`].
    pub register_session: RegisterSession,
    /// See [`Heartbeat`].
    pub heartbeat: Heartbeat,
    /// See [`CreateItem`].
    pub create_item: CreateItem,
    /// See [`ListItems`].
    pub list_items: ListItems,
    /// See [`ListCompleted`].
    pub list_completed: ListCompleted,
    /// See [`GetItem`].
    pub get_item: GetItem,
    /// See [`ExportItems`].
    pub export_items: ExportItems,
    /// See [`GetItemContext`].
    pub item_context: GetItemContext,
    /// See [`ItemHistory`].
    pub item_history: ItemHistory,
    /// See [`UpsertItems`].
    pub upsert_items: UpsertItems,
    /// See [`EditItem`].
    pub edit_item: EditItem,
    /// See [`MoveItem`].
    pub move_item: MoveItem,
    /// See [`HoldItem`].
    pub hold_item: HoldItem,
    /// See [`LiftHold`].
    pub lift_hold: LiftHold,
    /// See [`ReportedRuns`].
    pub reported_runs: ReportedRuns,
    /// See [`AnsweredItems`].
    pub answered_items: AnsweredItems,
    /// See [`Subtasks`].
    pub subtasks: Subtasks,
    /// See [`ItemReports`].
    pub item_reports: ItemReports,
    /// See [`RunSteps`].
    pub run_steps: RunSteps,
    /// See [`RunChangesKept`].
    pub run_changes: RunChangesKept,
    /// See [`RunPictures`].
    pub run_pictures: RunPictures,
    /// See [`RunReviewers`].
    pub run_reviewers: RunReviewers,
    /// See [`Labels`].
    pub labels: Labels,
    /// See [`SavedTexts`].
    pub saved_texts: SavedTexts,
    /// See [`RunMarking`].
    pub run_marking: RunMarking,
    /// See [`ListRuns`].
    pub list_runs: ListRuns,
    /// See [`RunWordsKept`].
    pub run_words: RunWordsKept,
    /// See [`WordPicturesKept`].
    pub word_pictures: WordPicturesKept,
    /// See [`RunListeners`].
    pub run_listeners: RunListeners,
    /// See [`RunOrders`].
    pub run_orders: RunOrders,
    /// See [`RunAsking`].
    pub run_asking: RunAsking,
    /// See [`RunSetups`].
    pub run_setups: RunSetups,
    /// See [`RunQuestions`].
    pub run_questions: RunQuestions,
    /// See [`AddNote`].
    pub add_note: AddNote,
    /// See [`ChangeNote`].
    pub change_note: ChangeNote,
    /// See [`RemoveNote`].
    pub remove_note: RemoveNote,
    /// See [`ReactToNote`].
    pub react_to_note: ReactToNote,
    /// See [`AttachFile`].
    pub attach_file: AttachFile,
    /// See [`ListFiles`].
    pub list_files: ListFiles,
    /// See [`OpenFile`].
    pub open_file: OpenFile,
    /// See [`RemoveFile`].
    pub remove_file: RemoveFile,
    /// See [`FollowItem`].
    pub follow_item: FollowItem,
    /// See [`News`].
    pub news: News,
    /// See [`LinkItems`].
    pub link_items: LinkItems,
    /// See [`UnlinkItems`].
    pub unlink_items: UnlinkItems,
    /// See [`DropItem`].
    pub drop_item: DropItem,
    /// See [`PublishItem`].
    pub publish_item: PublishItem,
    /// See [`SetStage`].
    pub set_stage: SetStage,
    /// See [`TellQa`].
    pub tell_qa: TellQa,
    /// See [`QaOutcomes`].
    pub qa_outcomes: QaOutcomes,
    /// See [`ApplyFact`].
    pub apply_fact: ApplyFact,
    /// See [`Ready`].
    pub ready: Ready,
    /// See [`AddDependency`].
    pub add_dependency: AddDependency,
    /// See [`RemoveDependency`].
    pub remove_dependency: RemoveDependency,
    /// See [`ClaimItem`].
    pub claim_item: ClaimItem,
    /// See [`ClaimPassing`].
    pub claim_passing: ClaimPassing,
    /// See [`TakeOver`].
    pub take_over: TakeOver,
    /// See [`Release`].
    pub release: Release,
    /// See [`NarrowClaim`].
    pub narrow_claim: NarrowClaim,
    /// See [`Complete`].
    pub complete: Complete,
    /// See [`GiveEvidence`].
    pub give_evidence: GiveEvidence,
    /// See [`StartReview`].
    pub start_review: StartReview,
    /// See [`DropPr`].
    pub drop_pr: DropPr,
    /// See [`ReportPr`].
    pub report_pr: ReportPr,
    /// See [`ReportPrState`].
    pub report_pr_state: ReportPrState,
    /// See [`ReviewClaims`].
    pub review_claims: ReviewClaims,
    /// See [`ListClaims`].
    pub list_claims: ListClaims,
    /// See [`ReadPrStatus`].
    pub pr_status: ReadPrStatus,
    /// See [`RecordFootprint`].
    pub record_footprint: RecordFootprint,
    /// See [`Status`].
    pub status: Status,
    /// See [`EditCheck`].
    pub edit_check: EditCheck,
    /// See [`Escalate`].
    pub escalate: Escalate,
    /// See [`GiveFeedback`].
    pub give_feedback: GiveFeedback,
    /// See [`ReadStats`].
    pub read_stats: ReadStats,
    /// See [`Grant`].
    pub grant: Grant,
    /// See [`RevokeGrant`].
    pub revoke_grant: RevokeGrant,
    /// See [`AskGrant`].
    pub ask_grant: AskGrant,
    /// See [`StartThread`].
    pub start_thread: StartThread,
    /// See [`PostMessage`].
    pub post_message: PostMessage,
    /// See [`Inbox`].
    pub inbox: Inbox,
    /// See [`ClaimDelivery`].
    pub claim_delivery: ClaimDelivery,
    /// See [`ListThreads`].
    pub list_threads: ListThreads,
    /// See [`ReadThread`].
    pub read_thread: ReadThread,
    /// See [`MarkRead`].
    pub mark_read: MarkRead,
    /// See [`MarkReadTogether`].
    pub mark_read_together: MarkReadTogether,
    /// See [`AckMessage`].
    pub ack: AckMessage,
    /// See [`Unacked`].
    pub unacked: Unacked,
    /// See [`SentStatus`].
    pub sent_status: SentStatus,
    /// See [`ListEvents`].
    pub list_events: ListEvents,
    /// See [`FollowEvents`].
    pub follow_events: FollowEvents,
    /// See [`InitProject`].
    pub init_project: InitProject,
    /// See [`OperateProject`].
    pub operate_project: OperateProject,
    /// See [`CreateMember`].
    pub create_member: CreateMember,
    /// See [`ChangeRole`].
    pub change_role: ChangeRole,
    /// See [`Invitations`].
    pub invitations: Invitations,
    /// See [`Proposals`].
    pub proposals: Proposals,
    /// See [`WriteDocument`].
    pub write_document: WriteDocument,
    /// Reads the documents of a project.
    pub read_documents: ReadDocuments,
    /// See [`EditDocument`].
    pub edit_document: EditDocument,
    /// See [`SettleDocumentConflict`].
    pub settle_document_conflict: SettleDocumentConflict,
    /// See [`MoveDocument`].
    pub move_document: MoveDocument,
    /// See [`RemoveDocument`].
    pub remove_document: RemoveDocument,
    /// See [`RestoreDocument`].
    pub restore_document: RestoreDocument,
    /// See [`EraseDocumentTexts`].
    pub erase_document_texts: EraseDocumentTexts,
    /// See [`WriteLive`].
    pub write_live: WriteLive,
    /// See [`LiveTickets`].
    pub live_tickets: LiveTickets,
    /// See [`RejoinDocument`].
    pub rejoin_document: RejoinDocument,
    /// See [`GatherLiveDocuments`].
    pub gather_live_documents: GatherLiveDocuments,
    /// See [`RewriteDocumentLinks`].
    pub rewrite_document_links: RewriteDocumentLinks,
    /// See [`JoinProject`].
    pub join_project: JoinProject,
    /// See [`MemberHoldings`].
    pub member_holdings: MemberHoldings,
    /// See [`ChangeProject`].
    pub change_project: ChangeProject,
    /// See [`NewProject`].
    pub new_project: NewProject,
    /// See [`EndProject`].
    pub end_project: EndProject,
    /// See [`EndingFacts`].
    pub ending_facts: EndingFacts,
    /// See [`EraseEnded`].
    pub erase_ended: EraseEnded,
    /// See [`RotateToken`].
    pub rotate_token: RotateToken,
    /// See [`RemoveMember`].
    pub remove_member: RemoveMember,
    /// See [`SetTrackerToken`].
    pub set_tracker_token: SetTrackerToken,
    /// See [`ClearTrackerToken`].
    pub clear_tracker_token: ClearTrackerToken,
    /// See [`ReadTrackerToken`].
    pub tracker_token_status: ReadTrackerToken,
    /// See [`ListTrackerTokens`].
    pub list_tracker_tokens: ListTrackerTokens,
    /// See [`DeleteThread`].
    pub delete_thread: DeleteThread,
    /// See [`Prune`].
    pub prune: Prune,
    /// See [`RevokeToken`].
    pub revoke_token: RevokeToken,
    /// See [`ApplySettings`].
    pub apply_settings: ApplySettings,
    /// See [`ForceRelease`].
    pub force_release: ForceRelease,
    /// See [`OpenUiSession`].
    pub open_ui_session: OpenUiSession,
    /// See [`SignInTickets`].
    pub sign_in_tickets: Arc<SignInTickets>,
    /// See [`SignInByMail`].
    pub sign_in_by_mail: SignInByMail,
    /// See [`MailOfMember`].
    pub mail_of_member: MailOfMember,
    /// See [`ResolveUiSession`].
    pub resolve_ui_session: ResolveUiSession,
    /// See [`CloseUiSession`].
    pub close_ui_session: CloseUiSession,
    /// See [`TakeSlot`].
    pub take_slot: TakeSlot,
    /// See [`ReleaseSlot`].
    pub release_slot: ReleaseSlot,
    /// See [`LeaveSlotQueue`].
    pub leave_slot_queue: LeaveSlotQueue,
    /// See [`ForceReleaseSlot`].
    pub force_release_slot: ForceReleaseSlot,
    /// See [`SlotRunBeat`].
    pub slot_run_beat: SlotRunBeat,
    /// See [`TakeOverSlot`].
    pub take_over_slot: TakeOverSlot,
    /// See [`SlotRunFinished`].
    pub slot_run_finished: SlotRunFinished,
    /// See [`Slots`].
    pub slots: Slots,
    /// See [`TickSlots`].
    pub tick_slots: TickSlots,
    /// See [`TakeWorktree`].
    pub take_worktree: TakeWorktree,
    /// See [`ReleaseWorktree`].
    pub release_worktree: ReleaseWorktree,
    /// See [`ForceReleaseWorktree`].
    pub force_release_worktree: ForceReleaseWorktree,
    /// See [`BeatWorktrees`].
    pub beat_worktrees: BeatWorktrees,
    /// See [`EndSession`].
    pub end_session: EndSession,
    /// See [`Worktrees`].
    pub worktrees: Worktrees,
    /// See [`TickWorktrees`].
    pub tick_worktrees: TickWorktrees,
    /// See [`TickHandovers`].
    pub tick_handovers: TickHandovers,
    /// See [`TickClaims`].
    pub tick_claims: TickClaims,
    /// See [`TrackerWorker`].
    pub tracker_worker: TrackerWorker,
    /// See [`TrackerIngestPass`].
    pub tracker_ingest: TrackerIngestPass,
    /// See [`TrackerForgePass`].
    pub tracker_forge: TrackerForgePass,
    /// See [`FileTrackerComment`].
    pub file_tracker_comment: FileTrackerComment,
    /// See [`FileTrackerLabel`].
    pub file_tracker_label: FileTrackerLabel,
    /// See [`TrackerStatus`].
    pub tracker_status: TrackerStatus,
    /// See [`RetryTrackerAction`].
    pub retry_tracker_action: RetryTrackerAction,
    /// See [`CancelTrackerAction`].
    pub cancel_tracker_action: CancelTrackerAction,
    /// See [`TickGrants`].
    pub tick_grants: TickGrants,
    /// See [`TickOverlaps`].
    pub tick_overlaps: TickOverlaps,
    /// See [`ManageChannels`].
    pub manage_channels: ManageChannels,
    /// See [`TickNotifications`].
    pub tick_notifications: TickNotifications,
    /// See [`SendNotifications`].
    pub send_notifications: SendNotifications,
    /// See [`TakeChannelLinks`].
    pub take_channel_links: TakeChannelLinks,
}

impl UseCases {
    /// Builds every use case.
    pub fn new(deps: &Dependencies) -> Self {
        let asks = Arc::new(RunAsks::default());
        let setup_asks = Arc::new(SetupAsks::default());
        let sign_in_tickets = Arc::new(SignInTickets::new(deps));
        let sign_in_by_mail = SignInByMail::new(deps, sign_in_tickets.clone());
        Self {
            authenticate: Authenticate::new(deps),
            me: Me::new(deps),
            first_steps: FirstSteps::new(deps),
            list_members: ListMembers::new(deps),
            register_session: RegisterSession::new(deps),
            heartbeat: Heartbeat::new(deps),
            create_item: CreateItem::new(deps),
            list_items: ListItems::new(deps),
            list_completed: ListCompleted::new(deps),
            get_item: GetItem::new(deps),
            export_items: ExportItems::new(deps),
            item_context: GetItemContext::new(deps),
            item_history: ItemHistory::new(deps),
            upsert_items: UpsertItems::new(deps),
            edit_item: EditItem::new(deps),
            move_item: MoveItem::new(deps),
            hold_item: HoldItem::new(deps),
            lift_hold: LiftHold::new(deps),
            reported_runs: ReportedRuns::new(deps),
            answered_items: AnsweredItems::new(deps),
            subtasks: Subtasks::new(deps),
            item_reports: ItemReports::new(deps),
            run_steps: RunSteps::new(deps),
            run_changes: RunChangesKept::new(deps),
            run_pictures: RunPictures::new(deps),
            run_reviewers: RunReviewers::new(deps),
            labels: Labels::new(deps),
            saved_texts: SavedTexts::new(deps),
            run_marking: RunMarking::new(deps),
            list_runs: ListRuns::new(deps),
            run_words: RunWordsKept::new(deps),
            word_pictures: WordPicturesKept::new(deps),
            run_listeners: RunListeners::new(deps, asks.clone(), setup_asks.clone()),
            run_orders: RunOrders::new(deps),
            run_asking: RunAsking::new(deps, asks),
            run_setups: RunSetups::new(deps, setup_asks),
            run_questions: RunQuestions::new(deps),
            add_note: AddNote::new(deps),
            change_note: ChangeNote::new(deps),
            remove_note: RemoveNote::new(deps),
            react_to_note: ReactToNote::new(deps),
            attach_file: AttachFile::new(deps),
            list_files: ListFiles::new(deps),
            open_file: OpenFile::new(deps),
            remove_file: RemoveFile::new(deps),
            follow_item: FollowItem::new(deps),
            news: News::new(deps),
            link_items: LinkItems::new(deps),
            unlink_items: UnlinkItems::new(deps),
            drop_item: DropItem::new(deps),
            publish_item: PublishItem::new(deps),
            set_stage: SetStage::new(deps),
            tell_qa: TellQa::new(deps),
            qa_outcomes: QaOutcomes::new(deps),
            apply_fact: ApplyFact::new(deps),
            ready: Ready::new(deps),
            add_dependency: AddDependency::new(deps),
            remove_dependency: RemoveDependency::new(deps),
            claim_item: ClaimItem::new(deps),
            claim_passing: ClaimPassing::new(deps),
            take_over: TakeOver::new(deps),
            release: Release::new(deps),
            narrow_claim: NarrowClaim::new(deps),
            complete: Complete::new(deps),
            give_evidence: GiveEvidence::new(deps),
            start_review: StartReview::new(deps),
            drop_pr: DropPr::new(deps),
            report_pr: ReportPr::new(deps),
            report_pr_state: ReportPrState::new(deps),
            review_claims: ReviewClaims::new(deps),
            list_claims: ListClaims::new(deps),
            pr_status: ReadPrStatus::new(deps),
            record_footprint: RecordFootprint::new(deps),
            status: Status::new(deps),
            edit_check: EditCheck::new(deps),
            escalate: Escalate::new(deps),
            give_feedback: GiveFeedback::new(deps),
            read_stats: ReadStats::new(deps),
            grant: Grant::new(deps),
            revoke_grant: RevokeGrant::new(deps),
            ask_grant: AskGrant::new(deps),
            start_thread: StartThread::new(deps),
            post_message: PostMessage::new(deps),
            inbox: Inbox::new(deps),
            claim_delivery: ClaimDelivery::new(deps),
            list_threads: ListThreads::new(deps),
            read_thread: ReadThread::new(deps),
            mark_read: MarkRead::new(deps),
            mark_read_together: MarkReadTogether::new(deps),
            ack: AckMessage::new(deps),
            unacked: Unacked::new(deps),
            sent_status: SentStatus::new(deps),
            list_events: ListEvents::new(deps),
            follow_events: FollowEvents::new(deps),
            init_project: InitProject::new(deps),
            operate_project: OperateProject::new(deps),
            create_member: CreateMember::new(deps),
            change_role: ChangeRole::new(deps),
            invitations: Invitations::new(deps),
            proposals: Proposals::new(deps),
            read_documents: ReadDocuments::new(deps),
            write_document: WriteDocument::new(deps),
            edit_document: EditDocument::new(deps),
            settle_document_conflict: SettleDocumentConflict::new(deps),
            move_document: MoveDocument::new(deps),
            remove_document: RemoveDocument::new(deps),
            restore_document: RestoreDocument::new(deps),
            erase_document_texts: EraseDocumentTexts::new(deps),
            write_live: WriteLive::new(deps),
            live_tickets: LiveTickets::new(deps),
            rejoin_document: RejoinDocument::new(deps),
            gather_live_documents: GatherLiveDocuments::new(deps),
            rewrite_document_links: RewriteDocumentLinks::new(deps),
            join_project: JoinProject::new(deps),
            member_holdings: MemberHoldings::new(deps),
            change_project: ChangeProject::new(deps),
            new_project: NewProject::new(deps),
            end_project: EndProject::new(deps),
            ending_facts: EndingFacts::new(deps),
            erase_ended: EraseEnded::new(deps),
            rotate_token: RotateToken::new(deps),
            remove_member: RemoveMember::new(deps),
            set_tracker_token: SetTrackerToken::new(deps),
            clear_tracker_token: ClearTrackerToken::new(deps),
            tracker_token_status: ReadTrackerToken::new(deps),
            list_tracker_tokens: ListTrackerTokens::new(deps),
            delete_thread: DeleteThread::new(deps),
            prune: Prune::new(deps),
            revoke_token: RevokeToken::new(deps),
            apply_settings: ApplySettings::new(deps),
            force_release: ForceRelease::new(deps),
            open_ui_session: OpenUiSession::new(deps),
            mail_of_member: MailOfMember::new(deps, &sign_in_by_mail),
            sign_in_by_mail,
            sign_in_tickets,
            resolve_ui_session: ResolveUiSession::new(deps),
            close_ui_session: CloseUiSession::new(deps),
            take_slot: TakeSlot::new(deps),
            release_slot: ReleaseSlot::new(deps),
            leave_slot_queue: LeaveSlotQueue::new(deps),
            force_release_slot: ForceReleaseSlot::new(deps),
            slot_run_beat: SlotRunBeat::new(deps),
            take_over_slot: TakeOverSlot::new(deps),
            slot_run_finished: SlotRunFinished::new(deps),
            slots: Slots::new(deps),
            tick_slots: TickSlots::new(deps),
            take_worktree: TakeWorktree::new(deps),
            release_worktree: ReleaseWorktree::new(deps),
            force_release_worktree: ForceReleaseWorktree::new(deps),
            beat_worktrees: BeatWorktrees::new(deps),
            end_session: EndSession::new(deps),
            worktrees: Worktrees::new(deps),
            tick_worktrees: TickWorktrees::new(deps),
            tick_handovers: TickHandovers::new(deps),
            tick_claims: TickClaims::new(deps),
            tracker_worker: TrackerWorker::new(deps),
            tracker_ingest: TrackerIngestPass::new(deps),
            tracker_forge: TrackerForgePass::new(deps),
            file_tracker_comment: FileTrackerComment::new(deps),
            file_tracker_label: FileTrackerLabel::new(deps),
            tracker_status: TrackerStatus::new(deps),
            retry_tracker_action: RetryTrackerAction::new(deps),
            cancel_tracker_action: CancelTrackerAction::new(deps),
            tick_grants: TickGrants::new(deps),
            tick_overlaps: TickOverlaps::new(deps),
            manage_channels: ManageChannels::new(deps),
            tick_notifications: TickNotifications::new(deps),
            send_notifications: SendNotifications::new(deps),
            take_channel_links: TakeChannelLinks::new(deps),
        }
    }
}

#[cfg(test)]
mod integration_refusals {
    use yw_domain::ids::{GrantId, ItemId, MessageId};
    use yw_domain::message::SessionLabel;
    use yw_domain::paths::RepoPath;
    use yw_domain::session::{AgentLabel, HostName};

    use super::testing::Env;
    use super::*;
    use crate::AppError;
    use crate::tracker_token::TrackerToken;

    #[tokio::test]
    async fn an_integration_is_refused_what_only_a_person_does() {
        let env = Env::new().await;
        let app = UseCases::new(&env.deps);
        let bot = &env.importer;
        let item = env.item("gh:acme/widgets#1").await;
        let session = env.alice.session;
        let refusals: Vec<Result<(), AppError>> = vec![
            app.status.execute(bot).await.map(|_| ()),
            app.register_session
                .execute(
                    bot,
                    RegisterSessionInput {
                        host: HostName::parse("worker").unwrap(),
                        label: SessionLabel::parse("worker/mcp").unwrap(),
                        agent: AgentLabel::parse("bot").unwrap(),
                        push: false,
                    },
                )
                .await
                .map(|_| ()),
            app.heartbeat.execute(bot, session, None).await.map(|_| ()),
            app.edit_check
                .execute(
                    bot,
                    EditCheckInput {
                        session,
                        paths: vec![RepoPath::parse("default:packages/billing/a.rs").unwrap()],
                        reserve: false,
                        checkout: None,
                        worktree: None,
                    },
                )
                .await
                .map(|_| ()),
            app.release.execute(bot, item).await.map(|_| ()),
            app.complete.execute(bot, ItemId(9_999)).await.map(|_| ()),
            app.revoke_grant
                .execute(bot, GrantId(9_999))
                .await
                .map(|_| ()),
            app.ask_grant
                .execute(
                    bot,
                    AskGrantInput {
                        item,
                        area: "billing".to_owned(),
                    },
                )
                .await
                .map(|_| ()),
            app.add_dependency
                .execute(
                    bot,
                    DependencyInput {
                        item,
                        blocked_by: ItemId(9_999),
                    },
                )
                .await
                .map(|_| ()),
            app.remove_dependency
                .execute(
                    bot,
                    DependencyInput {
                        item,
                        blocked_by: ItemId(9_999),
                    },
                )
                .await
                .map(|_| ()),
            app.ack.execute(bot, MessageId(9_999)).await.map(|_| ()),
            app.unacked.execute(bot).await.map(|_| ()),
            app.sent_status
                .execute(bot, MessageId(9_999))
                .await
                .map(|_| ()),
            app.set_tracker_token
                .execute(
                    bot,
                    TrackerToken::parse("ghp_madeUpToken0000000000000000000000007").unwrap(),
                )
                .await
                .map(|_| ()),
            app.clear_tracker_token.execute(bot).await.map(|_| ()),
            app.tracker_token_status.execute(bot).await.map(|_| ()),
        ];
        for (n, refusal) in refusals.into_iter().enumerate() {
            assert_eq!(refusal.unwrap_err().code(), "forbidden", "case {n}");
        }
        assert!(app.me.execute(bot).await.is_ok());
        assert!(app.list_members.execute(bot).await.is_ok());
        assert!(
            app.list_items
                .execute(bot, ItemQuery::default())
                .await
                .is_ok()
        );
        assert!(app.get_item.execute(bot, item).await.is_ok());
        assert!(app.ready.execute(bot).await.is_ok());
    }
}
