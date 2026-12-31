//! One event of every kind, for the tests that walk the whole event language.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use super::*;
use crate::colour::Colour;
use crate::commit::CommitSha;
use crate::document::{DocumentAuthor, DocumentPath, VersionCause};
use crate::escalation::EscalationSubject;
use crate::grant::GrantDecision;
use crate::handover::WithdrawReason;
use crate::ids::{
    ConflictId, DocumentId, FileId, GrantId, HoldId, MessageId, NoteId, ProposalId, SessionId,
    ThreadId, VersionId,
};
use crate::item::{
    ChangeReason, EvidenceDigest, ExternalRef, FieldChange, FileName, HoldKind, HoldText,
    ItemField, ItemMilestone, LiftReason, LinkKind, QaResult, QaSummary, Rank, Reaction,
    SourceStatus, Stage, Title, UntilItem,
};
use crate::label::{LabelChange, LabelName};
use crate::member::{PersonRole, Role};
use crate::paths::RepoPath;
use crate::project::ProjectName;
use crate::proposal::{CandidateDigest, ProposalPlace};
use crate::radar::{BranchName, BranchSourceKind, OrderRule, OverlapKind, OverlapOrder};
use crate::recipient::RecipientName;
use crate::repo::RepoId;
use crate::report::{DayCounts, Feedback, FeedbackReason, ReportDay};
use crate::review::PrRef;
use crate::run::{RunKey, RunState};
use crate::session::HostName;
use crate::slot::{Purpose, SlotName};
use crate::testing::{ALICE, BOB, area};
use crate::worktree::{HolderKind, WorktreeName};

/// The item most samples are about.
pub(crate) const ITEM: ItemId = ItemId(4);
/// The second item a sample names, when it names two.
pub(crate) const OTHER: ItemId = ItemId(5);

/// The parser's own list of kind names, read from the answer it gives a name it does not know:
/// the parser is generated from the enum, so it lists every variant.
pub(crate) fn parsed_names() -> BTreeSet<String> {
    let unknown = serde_json::json!({"kind": "no_such_kind", "payload": {}});
    let error = serde_json::from_value::<EventKind>(unknown)
        .unwrap_err()
        .to_string();
    let (_, listed) = error
        .split_once("expected one of ")
        .unwrap_or_else(|| panic!("{error}"));
    listed
        .split(", ")
        .map(|name| name.trim_matches('`').to_owned())
        .collect()
}

/// One event of each kind, about [`ITEM`] (and [`OTHER`] where a kind names a second item).
pub(crate) fn one_of_each() -> Vec<EventKind> {
    let host = HostName::parse("laptop").unwrap();
    let areas = BTreeSet::from([area("api:billing")]);
    let repo = RepoId::parse("api").unwrap();
    let branch = BranchName::parse("alice/4-rates").unwrap();
    let slot = SlotName::parse("deploy:prod").unwrap();
    let purpose = Purpose::parse("ship 2.4").unwrap();
    let pr = PrRef::parse("acme/api#12").unwrap();
    let worktree = WorktreeName::parse("worktree2").unwrap();
    let one = || SlotMember {
        slot: slot.clone(),
        member: ALICE,
    };
    let passing = AreaPassing {
        area: area("api:billing"),
        from: OTHER,
        to: ITEM,
    };
    let reason = ChangeReason::parse("triaged with the team").unwrap();
    vec![
        EventKind::ItemCreated(ItemCreated {
            item: ITEM,
            external_ref: None,
            title: Title::parse("Rounding in invoices").unwrap(),
            by: ALICE,
            similar_unchecked: Some(ChangeReason::parse("imported from the old board").unwrap()),
            parent: Some(OTHER),
        }),
        EventKind::Claimed(Claimed {
            item: ITEM,
            member: ALICE,
            session: SessionId(1),
            host: host.clone(),
            areas: areas.clone(),
        }),
        EventKind::Renewed(Renewed {
            item: ITEM,
            member: ALICE,
            session: SessionId(1),
            host: host.clone(),
            areas: areas.clone(),
        }),
        EventKind::TakenOver(TakenOver {
            item: ITEM,
            member: BOB,
            previous: ALICE,
            session: SessionId(2),
            host: host.clone(),
            areas: areas.clone(),
        }),
        EventKind::Released(Released {
            item: ITEM,
            member: BOB,
        }),
        EventKind::Completed(Completed {
            item: ITEM,
            member: BOB,
        }),
        EventKind::ItemReopened(ItemReopened {
            item: ITEM,
            by: ALICE,
        }),
        EventKind::ForceReleased(ForceReleased {
            item: ITEM,
            member: BOB,
            by: Some(ALICE),
        }),
        EventKind::ReleasedStale(ReleasedStale {
            item: ITEM,
            member: BOB,
            last_seen: OffsetDateTime::UNIX_EPOCH,
        }),
        EventKind::AreasReturned(AreasReturned {
            item: ITEM,
            member: BOB,
            areas: areas.clone(),
        }),
        EventKind::AreasHandedOn(AreasHandedOn {
            item: ITEM,
            member: BOB,
            areas: areas.clone(),
            state: SourceStatus::parse("Ready for QA").unwrap(),
        }),
        EventKind::Reserved(Reserved {
            item: ITEM,
            member: BOB,
            areas: areas.clone(),
            paths: BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]),
        }),
        EventKind::Granted(Granted {
            grant: GrantId(1),
            item: ITEM,
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            decided: GrantDecision::Holder,
            asked_at: None,
        }),
        EventKind::GrantRevoked(GrantRevoked {
            grant: GrantId(1),
            item: ITEM,
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            cause: GrantEnd::Revoked,
            by: Some(ALICE),
        }),
        EventKind::ThreadStarted(ThreadStarted {
            thread: ThreadId(7),
            author: Some(ALICE),
            item: Some(ITEM),
        }),
        EventKind::MessagePosted(MessagePosted {
            thread: ThreadId(7),
            message: MessageId(8),
            author: Some(ALICE),
        }),
        EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
        EventKind::ItemUpdated(ItemUpdated {
            item: ITEM,
            by: ALICE,
            from_tracker: true,
        }),
        EventKind::DependencyAdded(DependencyAdded {
            item: ITEM,
            blocked_by: OTHER,
            by: ALICE,
        }),
        EventKind::DependencyRemoved(DependencyRemoved {
            item: ITEM,
            blocked_by: OTHER,
            by: ALICE,
        }),
        EventKind::Acked(Acked {
            thread: ThreadId(7),
            message: MessageId(8),
            by: BOB,
        }),
        EventKind::WideClaimed(WideClaimed {
            item: ITEM,
            member: ALICE,
            areas: areas.clone(),
        }),
        EventKind::WideGrantedByAck(WideGrantedByAck {
            grant: GrantId(2),
            item: ITEM,
            area: area("api:billing"),
            by: BOB,
            to: ALICE,
            decided: GrantDecision::Holder,
        }),
        EventKind::SlotTaken(SlotTaken {
            slot: slot.clone(),
            member: ALICE,
            purpose: purpose.clone(),
        }),
        EventKind::SlotRenewed(one()),
        EventKind::SlotQueued(SlotQueued {
            slot: slot.clone(),
            member: ALICE,
            purpose: purpose.clone(),
        }),
        EventKind::SlotLeft(one()),
        EventKind::SlotOffered(one()),
        EventKind::SlotOfferLapsed(one()),
        EventKind::SlotReleased(SlotReleased {
            slot: slot.clone(),
            member: ALICE,
            exit: None,
        }),
        EventKind::SlotExpired(one()),
        EventKind::SlotForceReleased(SlotForceReleased {
            slot: slot.clone(),
            member: ALICE,
            by: Some(BOB),
            cause: ForceCause::Admin,
        }),
        EventKind::SlotStalled(one()),
        EventKind::SlotResumed(one()),
        EventKind::SlotStallTakenOver(SlotStallTakenOver {
            slot,
            member: BOB,
            previous: ALICE,
            purpose: purpose.clone(),
        }),
        EventKind::Escalated(Escalated {
            subject: EscalationSubject::Item(ITEM),
            by: BOB,
            by_dibs: false,
        }),
        EventKind::MemberRemoved(MemberRemoved {
            member: BOB,
            by: Some(ALICE),
        }),
        EventKind::ProjectChanged(ProjectChanged {
            name: Some(ProjectName::parse("The widgets shop").unwrap()),
            colour: Colour::Teal,
            by: Some(ALICE),
        }),
        EventKind::MemberRoleChanged(MemberRoleChanged {
            member: BOB,
            from: PersonRole::Member,
            to: PersonRole::Admin,
            by: ALICE,
        }),
        EventKind::MemberJoined(MemberJoined {
            member: BOB,
            role: Role::Member,
            invited_by: Some(ALICE),
        }),
        EventKind::InvitationMade(InvitationMade {
            role: PersonRole::Member,
            by: ALICE,
        }),
        EventKind::InvitationWithdrawn(InvitationWithdrawn { by: BOB }),
        EventKind::ProjectEnding(ProjectEnding {
            at: OffsetDateTime::UNIX_EPOCH,
            by: Some(ALICE),
        }),
        EventKind::ProjectKept(ProjectKept { by: Some(BOB) }),
        EventKind::Pruned(Pruned {
            counts: PruneCounts::default(),
        }),
        EventKind::ThreadDeleted(ThreadDeleted {
            thread: ThreadId(7),
            by: None,
        }),
        EventKind::ReviewStarted(ReviewStarted {
            item: ITEM,
            member: ALICE,
            prs: BTreeSet::from([pr.clone()]),
        }),
        EventKind::PrMerged(PrMerged {
            item: ITEM,
            member: ALICE,
            pr: pr.clone(),
            delivered: Some(true),
        }),
        EventKind::PrClosed(PrReported {
            item: ITEM,
            member: ALICE,
            pr: pr.clone(),
        }),
        EventKind::PrDropped(PrReported {
            item: ITEM,
            member: ALICE,
            pr: pr.clone(),
        }),
        EventKind::ReviewEnded(ReviewEnded {
            item: ITEM,
            member: ALICE,
            by: Some(ALICE),
        }),
        EventKind::CompletedByMerge(CompletedByMerge {
            item: ITEM,
            member: ALICE,
        }),
        EventKind::CompletedByClose(CompletedByClose {
            item: ITEM,
            member: ALICE,
        }),
        EventKind::BranchRecorded(BranchRecorded {
            item: ITEM,
            member: ALICE,
            repo: repo.clone(),
            branch: branch.clone(),
            source: BranchSourceKind::Worktree,
        }),
        EventKind::FootprintChanged(FootprintChanged {
            item: ITEM,
            member: ALICE,
            repo: repo.clone(),
            branch,
            paths: 2,
            truncated: false,
        }),
        EventKind::OverlapFound(OverlapFound {
            kind: OverlapKind::SameFile,
            items: BTreeSet::from([ITEM, OTHER]),
            pr: None,
            paths: BTreeSet::new(),
        }),
        EventKind::OverlapOrdered(OverlapOrdered {
            kind: OverlapKind::Contract,
            items: BTreeSet::from([ITEM, OTHER]),
            order: OverlapOrder::First {
                item: OTHER,
                because: OrderRule::Priority,
            },
            changed: false,
        }),
        EventKind::YieldRequested(passing.clone()),
        EventKind::AreaHandedOver(passing),
        EventKind::ClaimNarrowed(ClaimNarrowed {
            item: ITEM,
            member: ALICE,
            areas: areas.clone(),
        }),
        EventKind::ClaimPassed(ClaimPassed {
            item: ITEM,
            member: ALICE,
            run: RunKey::parse("r-0123456789ab").unwrap(),
            to: ClaimOwner::Run,
        }),
        EventKind::WaitWithdrawn(WaitWithdrawn {
            area: area("api:billing"),
            from: OTHER,
            to: ITEM,
            reason: WithdrawReason::Stale,
        }),
        EventKind::YieldUnescalated(YieldUnescalated {
            area: area("api:billing"),
            from: OTHER,
            to: ITEM,
            reason: UnescalatedReason::NoArbiters,
        }),
        EventKind::HookReported(HookReported {
            member: ALICE,
            host: host.clone(),
            day: ReportDay::parse("2026-03-02").unwrap(),
            counts: DayCounts::new(std::collections::BTreeMap::new(), Vec::new()).unwrap(),
        }),
        EventKind::FeedbackGiven(FeedbackGiven {
            member: BOB,
            about: Feedback::Conflict { repo, area: None },
            reason: FeedbackReason::parse("both changed the rounding").unwrap(),
        }),
        EventKind::PrStateReported(PrStateReported {
            pr: pr.clone(),
            mergeable: true,
        }),
        EventKind::PrHeadChanged(PrHeadChanged {
            pr: pr.clone(),
            head: CommitSha::parse("3f2a91c").unwrap(),
        }),
        EventKind::WorktreeTaken(WorktreeTaken {
            member: ALICE,
            host: host.clone(),
            worktree: worktree.clone(),
            holder: HolderKind::Agent,
            purpose: purpose.clone(),
        }),
        EventKind::WorktreeReleased(WorktreeReleased {
            member: ALICE,
            host,
            worktree,
            holder: HolderKind::Agent,
            purpose,
            cause: WorktreeReleaseCause::Released,
            by: None,
        }),
        EventKind::RunMoved(RunMoved {
            run: RunKey::parse("r-0123456789ab").unwrap(),
            member: ALICE,
            items: vec![ITEM, OTHER],
            state: RunState::Checking,
            held_up: false,
        }),
        EventKind::CandidateMoved(CandidateMoved {
            proposal: ProposalId(7),
            candidate: CandidateDigest::parse(&"c".repeat(64)).unwrap(),
            recipient: RecipientName::parse("production").unwrap(),
            by: BOB,
            to: ProposalPlace::Approved,
        }),
        EventKind::DocumentChanged(DocumentChanged {
            document: DocumentId(11),
            path: DocumentPath::parse("Decisions/late fees.md").unwrap(),
            was: Some(DocumentPath::parse("late fees.md").unwrap()),
            version: VersionId(12),
            cause: Some(VersionCause::Moved),
            authors: vec![DocumentAuthor::Member(ALICE)],
            run: Some(RunKey::parse("r-0123456789ab").unwrap()),
            opened: vec![ConflictId(13)],
            settled: vec![ConflictId(14)],
        }),
        EventKind::ItemChanged(ItemChanged {
            item: ITEM,
            by: ALICE,
            reason: reason.clone(),
            changes: vec![FieldChange {
                field: ItemField::Severity,
                before: None,
                after: Some("S2".to_owned()),
            }],
        }),
        EventKind::ItemMoved(ItemMoved {
            item: ITEM,
            by: ALICE,
            reason: reason.clone(),
            before: Rank::parse("V").unwrap(),
            after: Rank::parse("F").unwrap(),
        }),
        EventKind::HoldSet(HoldSet {
            item: ITEM,
            hold: HoldId(9),
            kind: HoldKind::UntilItem(UntilItem {
                item: OTHER,
                reaches: ItemMilestone::Merged,
            }),
            text: HoldText::parse("waits for the new rates").unwrap(),
            by: ALICE,
        }),
        EventKind::HoldLifted(HoldLifted {
            item: ITEM,
            hold: HoldId(9),
            by: None,
            reason: LiftReason::PrMerged {
                item: OTHER,
                pr: pr.clone(),
            },
        }),
        EventKind::NoteAdded(NoteAdded {
            item: ITEM,
            note: NoteId(11),
            by: BOB,
            publish: true,
            from_tracker: false,
        }),
        EventKind::NoteChanged(AuthoredNote {
            item: ITEM,
            note: NoteId(12),
            by: BOB,
        }),
        EventKind::NoteRemoved(AuthoredNote {
            item: ITEM,
            note: NoteId(12),
            by: BOB,
        }),
        EventKind::NoteReacted(NoteReacted {
            item: ITEM,
            note: NoteId(11),
            by: ALICE,
            reaction: Reaction::Looking,
            given: true,
        }),
        EventKind::FileAttached(HandledFile {
            item: ITEM,
            file: FileId(21),
            by: BOB,
            name: FileName::parse("rates.png").unwrap(),
        }),
        EventKind::FileRemoved(HandledFile {
            item: ITEM,
            file: FileId(21),
            by: ALICE,
            name: FileName::parse("rates.png").unwrap(),
        }),
        EventKind::Linked(Linked {
            from: OTHER,
            to: ITEM,
            kind: LinkKind::FollowUp,
            by: ALICE,
        }),
        EventKind::Unlinked(Unlinked {
            from: OTHER,
            to: ITEM,
            kind: LinkKind::FollowUp,
            by: BOB,
            reason: ChangeReason::parse("the work was split another way").unwrap(),
        }),
        EventKind::ItemDropped(ItemDropped {
            item: OTHER,
            by: ALICE,
            into: Some(ITEM),
            reason: None,
        }),
        EventKind::StageChanged(StageChanged {
            item: ITEM,
            by: BOB,
            reason,
            from: Stage::InReview,
            to: Stage::ReadyForQa,
            from_tracker: false,
        }),
        EventKind::EvidenceGiven(EvidenceGiven {
            item: ITEM,
            by: BOB,
            digest: EvidenceDigest::parse(&"e".repeat(64)).unwrap(),
            run_checks: false,
        }),
        EventKind::QaTold(QaTold {
            item: ITEM,
            by: BOB,
            result: QaResult::Blocked,
            commit: Some(CommitSha::parse("3f2a91c").unwrap()),
            summary: QaSummary::parse("The invoice shows two addresses").unwrap(),
            needs_person: Some(HoldText::parse("Which address should it show?").unwrap()),
            hold: Some(HoldId(10)),
            lifted: Some(HoldId(9)),
        }),
        EventKind::ItemPublished(ItemPublished {
            item: ITEM,
            reference: ExternalRef::parse("gh:acme/widgets#42").unwrap(),
        }),
        EventKind::LabelChanged(LabelChanged {
            by: ALICE,
            label: LabelName::parse("defect").unwrap(),
            change: LabelChange::Renamed {
                before: LabelName::parse("bug").unwrap(),
            },
        }),
    ]
}
