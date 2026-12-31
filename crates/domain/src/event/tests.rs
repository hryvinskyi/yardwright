use std::collections::BTreeSet;

use super::*;
use crate::escalation::EscalationSubject;
use crate::grant::GrantDecision;
use crate::handover::WithdrawReason;
use crate::ids::{GrantId, MessageId, SessionId, ThreadId};
use crate::item::{ExternalRef, SourceStatus, Title};
use crate::paths::RepoPath;
use crate::radar::{BranchName, BranchSourceKind, OrderRule, Overlap, OverlapKind, OverlapOrder};
use crate::repo::RepoId;
use crate::report::{DayCounts, Feedback, FeedbackReason, ReportDay};
use crate::review::PrRef;
use crate::session::HostName;
use crate::slot::{Purpose, RunExit, SlotName};
use crate::testing::{ALICE, BOB, area};

fn every_kind() -> Vec<EventKind> {
    let item = ItemId(4);
    let host = HostName::parse("laptop").unwrap();
    let areas = BTreeSet::from([area("api:billing"), area("web:checkout")]);
    vec![
        EventKind::ItemCreated(ItemCreated {
            item,
            external_ref: Some(ExternalRef::parse("gh:acme/web#12").unwrap()),
            title: Title::parse("Rounding in invoices").unwrap(),
            by: ALICE,
            similar_unchecked: None,
            parent: Some(ItemId(3)),
        }),
        EventKind::Claimed(Claimed {
            item,
            member: ALICE,
            session: SessionId(1),
            host: host.clone(),
            areas: areas.clone(),
        }),
        EventKind::Renewed(Renewed {
            item,
            member: ALICE,
            session: SessionId(2),
            host: host.clone(),
            areas: areas.clone(),
        }),
        EventKind::TakenOver(TakenOver {
            item,
            member: BOB,
            previous: ALICE,
            session: SessionId(3),
            host,
            areas,
        }),
        EventKind::Released(Released { item, member: BOB }),
        EventKind::Completed(Completed { item, member: BOB }),
        EventKind::ForceReleased(ForceReleased {
            item,
            member: BOB,
            by: Some(ALICE),
        }),
        EventKind::Reserved(Reserved {
            item,
            member: BOB,
            areas: BTreeSet::from([area("api:search")]),
            paths: BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]),
        }),
        EventKind::Granted(Granted {
            grant: GrantId(1),
            item,
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            decided: GrantDecision::Holder,
            asked_at: None,
        }),
        EventKind::GrantRevoked(GrantRevoked {
            grant: GrantId(1),
            item,
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            cause: GrantEnd::GranteeLeft,
            by: None,
        }),
        EventKind::ThreadStarted(ThreadStarted {
            thread: ThreadId(5),
            author: Some(ALICE),
            item: Some(item),
        }),
        EventKind::MessagePosted(MessagePosted {
            thread: ThreadId(5),
            message: MessageId(6),
            author: Some(ALICE),
        }),
        EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
        EventKind::ItemUpdated(ItemUpdated {
            item,
            by: BOB,
            from_tracker: false,
        }),
        EventKind::DependencyAdded(DependencyAdded {
            item,
            blocked_by: ItemId(5),
            by: BOB,
        }),
        EventKind::DependencyRemoved(DependencyRemoved {
            item,
            blocked_by: ItemId(5),
            by: ALICE,
        }),
        EventKind::Acked(Acked {
            thread: ThreadId(5),
            message: MessageId(6),
            by: BOB,
        }),
        EventKind::WideClaimed(WideClaimed {
            item,
            member: ALICE,
            areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
        }),
        EventKind::WideGrantedByAck(WideGrantedByAck {
            grant: GrantId(2),
            item,
            area: area("api:billing"),
            by: BOB,
            to: ALICE,
            decided: GrantDecision::Untouched,
        }),
        EventKind::Escalated(Escalated {
            subject: EscalationSubject::Item(item),
            by: BOB,
            by_dibs: false,
        }),
        EventKind::Escalated(Escalated {
            subject: EscalationSubject::Thread(ThreadId(5)),
            by: ALICE,
            by_dibs: true,
        }),
        EventKind::MemberRemoved(MemberRemoved {
            member: BOB,
            by: Some(ALICE),
        }),
        EventKind::Pruned(Pruned {
            counts: PruneCounts {
                threads: 2,
                messages: 5,
                events: 40,
                ..PruneCounts::default()
            },
        }),
        EventKind::ThreadDeleted(ThreadDeleted {
            thread: ThreadId(5),
            by: None,
        }),
        EventKind::ThreadStarted(ThreadStarted {
            thread: ThreadId(8),
            author: None,
            item: None,
        }),
        EventKind::ItemReopened(ItemReopened { item, by: ALICE }),
    ]
}

fn slot_kinds() -> Vec<EventKind> {
    let slot = SlotName::parse("deploy:prod").unwrap();
    let purpose = Purpose::parse("ship 2.4").unwrap();
    let one = || SlotMember {
        slot: slot.clone(),
        member: ALICE,
    };
    vec![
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
            exit: Some(RunExit::Code(3)),
        }),
        EventKind::SlotExpired(one()),
        EventKind::SlotForceReleased(SlotForceReleased {
            slot: slot.clone(),
            member: ALICE,
            by: Some(BOB),
            cause: ForceCause::SlotRemoved,
        }),
        EventKind::SlotStalled(one()),
        EventKind::SlotResumed(one()),
        EventKind::SlotStallTakenOver(SlotStallTakenOver {
            slot,
            member: BOB,
            previous: ALICE,
            purpose,
        }),
    ]
}

#[test]
fn slot_events_round_trip_and_carry_the_slot_its_members_and_purpose_only() {
    let allowed = [
        "slot", "member", "purpose", "exit", "by", "cause", "previous",
    ];
    for kind in slot_kinds() {
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        assert!(kind.name().starts_with("slot_"));
        assert_eq!(value["payload"]["slot"], "deploy:prod");
        for field in value["payload"].as_object().unwrap().keys() {
            assert!(
                allowed.contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
        assert_eq!(kind.slot().map(SlotName::as_str), Some("deploy:prod"));
        assert_eq!((kind.message(), kind.thread()), (None, None));
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }
    let members: Vec<BTreeSet<MemberId>> = slot_kinds().iter().map(EventKind::members).collect();
    assert_eq!(members[8], BTreeSet::from([ALICE, BOB]));
    assert_eq!(members[11], BTreeSet::from([ALICE, BOB]));
    assert!(
        members[..8]
            .iter()
            .all(|named| *named == BTreeSet::from([ALICE]))
    );
    let released = serde_json::to_value(&slot_kinds()[6]).unwrap();
    assert_eq!(released["payload"]["exit"], serde_json::json!({"code": 3}));
    assert_eq!(every_kind()[0].slot(), None);
}

fn review_kinds() -> Vec<EventKind> {
    let item = ItemId(4);
    let pr = PrRef::parse("acme/api#12").unwrap();
    vec![
        EventKind::ReviewStarted(ReviewStarted {
            item,
            member: ALICE,
            prs: BTreeSet::from([pr.clone(), PrRef::parse("acme/web#3").unwrap()]),
        }),
        EventKind::PrMerged(PrMerged {
            item,
            member: ALICE,
            pr: pr.clone(),
            delivered: Some(true),
        }),
        EventKind::PrClosed(PrReported {
            item,
            member: ALICE,
            pr: pr.clone(),
        }),
        EventKind::PrDropped(PrReported {
            item,
            member: ALICE,
            pr,
        }),
        EventKind::ReviewEnded(ReviewEnded {
            item,
            member: ALICE,
            by: None,
        }),
        EventKind::CompletedByMerge(CompletedByMerge {
            item,
            member: ALICE,
        }),
        EventKind::CompletedByClose(CompletedByClose {
            item,
            member: ALICE,
        }),
    ]
}

#[test]
fn review_events_round_trip_and_carry_the_item_its_holder_pull_requests_and_the_delivery_only() {
    let allowed = ["item", "member", "prs", "pr", "delivered"];
    for kind in review_kinds() {
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        assert_eq!(value["payload"]["item"], 4);
        for field in value["payload"].as_object().unwrap().keys() {
            assert!(
                allowed.contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
        assert_eq!(kind.members(), BTreeSet::from([ALICE]));
        assert_eq!(
            (kind.message(), kind.thread(), kind.slot()),
            (None, None, None)
        );
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }
    let started = serde_json::to_value(&review_kinds()[0]).unwrap();
    assert_eq!(
        started["payload"]["prs"],
        serde_json::json!(["acme/api#12", "acme/web#3"])
    );
}

#[test]
fn a_merge_logged_before_events_told_of_the_delivery_is_read_as_not_saying() {
    let mut before = serde_json::to_value(&review_kinds()[1]).unwrap();
    let payload = before["payload"].as_object_mut().unwrap();
    assert_eq!(payload.remove("delivered"), Some(serde_json::json!(true)));
    let read: EventKind = serde_json::from_value(before.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), before);
}

#[test]
fn radar_events_round_trip_and_carry_ids_branches_counts_and_overlap_paths_only() {
    let item = ItemId(4);
    let repo = RepoId::parse("api").unwrap();
    let branch = BranchName::parse("alice/4-rates").unwrap();
    let kinds = [
        EventKind::BranchRecorded(BranchRecorded {
            item,
            member: ALICE,
            repo: repo.clone(),
            branch: branch.clone(),
            source: BranchSourceKind::Worktree,
        }),
        EventKind::FootprintChanged(FootprintChanged {
            item,
            member: ALICE,
            repo,
            branch,
            paths: 2,
            truncated: false,
        }),
        EventKind::OverlapFound(OverlapFound {
            kind: OverlapKind::SameFile,
            items: BTreeSet::from([item, ItemId(5)]),
            pr: None,
            paths: BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]),
        }),
    ];
    let names: Vec<&str> = kinds.iter().map(EventKind::name).collect();
    assert_eq!(
        names,
        ["branch_recorded", "footprint_changed", "overlap_found"]
    );
    for kind in &kinds {
        let value = serde_json::to_value(kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(&back, kind);
        assert_eq!(
            (
                kind.message(),
                kind.thread(),
                kind.slot(),
                kind.completion()
            ),
            (None, None, None, None)
        );
    }
    assert_eq!(
        serde_json::to_value(&kinds[1]).unwrap()["payload"],
        serde_json::json!({"item": 4, "member": 1, "repo": "api", "branch": "alice/4-rates",
                           "paths": 2, "truncated": false})
    );
    assert_eq!(
        serde_json::to_value(&kinds[2]).unwrap()["payload"],
        serde_json::json!({"kind": "same_file", "items": [4, 5], "pr": null,
                           "paths": ["api:config/app.yaml"]})
    );
    assert_eq!(kinds[0].members(), BTreeSet::from([ALICE]));
    assert!(
        kinds[2].members().is_empty(),
        "an overlap names items, not members"
    );
}

#[test]
fn a_recorded_branch_names_its_source_and_one_stored_without_a_source_was_a_checkouts() {
    let recorded = |source| {
        EventKind::BranchRecorded(BranchRecorded {
            item: ItemId(4),
            member: ALICE,
            repo: RepoId::parse("api").unwrap(),
            branch: BranchName::parse("alice/4-rates").unwrap(),
            source,
        })
    };
    for (source, name) in [
        (BranchSourceKind::PullRequest, "pull_request"),
        (BranchSourceKind::Worktree, "worktree"),
        (BranchSourceKind::Named, "named"),
        (BranchSourceKind::Checkout, "checkout"),
    ] {
        let value = serde_json::to_value(recorded(source)).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"item": 4, "member": 1, "repo": "api",
                               "branch": "alice/4-rates", "source": name})
        );
        assert_eq!(source.code(), name);
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, recorded(source));
    }
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "branch_recorded",
        "payload": {"item": 4, "member": 1, "repo": "api", "branch": "alice/4-rates"}
    }))
    .unwrap();
    assert_eq!(before, recorded(BranchSourceKind::Checkout));
}

#[test]
fn handover_events_round_trip_and_carry_areas_items_and_the_narrowing_holder_only() {
    let passing = AreaPassing {
        area: area("api:billing"),
        from: ItemId(7),
        to: ItemId(4),
    };
    let kinds = [
        EventKind::YieldRequested(passing.clone()),
        EventKind::AreaHandedOver(passing),
        EventKind::ClaimNarrowed(ClaimNarrowed {
            item: ItemId(7),
            member: ALICE,
            areas: BTreeSet::from([area("api:billing"), area("api:search")]),
        }),
        EventKind::WaitWithdrawn(WaitWithdrawn {
            area: area("api:billing"),
            from: ItemId(7),
            to: ItemId(4),
            reason: WithdrawReason::HolderChanged,
        }),
        EventKind::YieldUnescalated(YieldUnescalated {
            area: area("api:billing"),
            from: ItemId(7),
            to: ItemId(4),
            reason: UnescalatedReason::NoArbiters,
        }),
    ];
    let names: Vec<&str> = kinds.iter().map(EventKind::name).collect();
    assert_eq!(
        names,
        [
            "yield_requested",
            "area_handed_over",
            "claim_narrowed",
            "wait_withdrawn",
            "yield_unescalated"
        ]
    );
    for kind in &kinds {
        let value = serde_json::to_value(kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(&back, kind);
        assert_eq!(
            (
                kind.message(),
                kind.thread(),
                kind.slot(),
                kind.completion()
            ),
            (None, None, None, None)
        );
    }
    assert_eq!(
        serde_json::to_value(&kinds[0]).unwrap()["payload"],
        serde_json::json!({"area": "api:billing", "from": 7, "to": 4})
    );
    assert_eq!(
        serde_json::to_value(&kinds[2]).unwrap()["payload"],
        serde_json::json!({"item": 7, "member": 1, "areas": ["api:billing", "api:search"]})
    );
    assert_eq!(
        serde_json::to_value(&kinds[3]).unwrap()["payload"],
        serde_json::json!({"area": "api:billing", "from": 7, "to": 4, "reason": "holder_changed"})
    );
    assert_eq!(
        serde_json::to_value(&kinds[4]).unwrap()["payload"]["reason"],
        "no_arbiters"
    );
    assert!(kinds[0].members().is_empty() && kinds[1].members().is_empty());
    assert!(kinds[3].members().is_empty() && kinds[4].members().is_empty());
    assert_eq!(kinds[2].members(), BTreeSet::from([ALICE]));
}

fn report_kinds() -> Vec<EventKind> {
    use crate::report::{DurationBuckets, HookDurations, HookEventName, RefusalId, Tally as T};
    use crate::session::AgentLabel;
    let counts = DayCounts::new(
        std::collections::BTreeMap::from([(T::HeldBy, 2), (T::SwitchedOff, 1)]),
        vec![HookDurations {
            agent: AgentLabel::parse("neutral").unwrap(),
            event: HookEventName::parse("before_tool").unwrap(),
            buckets: DurationBuckets::new([3, 1, 0, 0, 0, 0, 0]),
        }],
    )
    .unwrap();
    vec![
        EventKind::HookReported(HookReported {
            member: ALICE,
            host: HostName::parse("laptop").unwrap(),
            day: ReportDay::parse("2026-03-02").unwrap(),
            counts,
        }),
        EventKind::FeedbackGiven(FeedbackGiven {
            member: BOB,
            about: Feedback::FalseRefusal {
                refusal: RefusalId::parse("r-7f3a").unwrap(),
                tally: Some(T::HeldBy),
            },
            reason: FeedbackReason::parse("the area was released").unwrap(),
        }),
        EventKind::FeedbackGiven(FeedbackGiven {
            member: BOB,
            about: Feedback::Conflict {
                repo: RepoId::parse("api").unwrap(),
                area: Some(area("api:billing")),
            },
            reason: FeedbackReason::parse("both changed the rounding").unwrap(),
        }),
        EventKind::PrStateReported(PrStateReported {
            pr: PrRef::parse("acme/widgets#7").unwrap(),
            mergeable: false,
        }),
    ]
}

#[test]
fn report_events_carry_counts_kinds_and_areas_only_and_are_kept_between_their_member_and_admins() {
    let kinds = report_kinds();
    for kind in &kinds {
        let value = serde_json::to_value(kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(&back, kind);
        assert_eq!(
            (kind.message(), kind.thread(), kind.slot()),
            (None, None, None)
        );
    }
    assert_eq!(
        serde_json::to_value(&kinds[0]).unwrap()["payload"],
        serde_json::json!({
            "member": 1,
            "host": "laptop",
            "day": "2026-03-02",
            "counts": {"held_by": 2, "switched_off": 1},
            "durations": [
                {"agent": "neutral", "event": "before_tool", "buckets": [3, 1, 0, 0, 0, 0, 0]}
            ],
        })
    );
    assert_eq!(
        serde_json::to_value(&kinds[1]).unwrap()["payload"],
        serde_json::json!({
            "member": 2,
            "about": {"kind": "false_refusal", "refusal": "r-7f3a", "tally": "held_by"},
            "reason": "the area was released",
        })
    );
    assert_eq!(
        serde_json::to_value(&kinds[2]).unwrap()["payload"]["about"],
        serde_json::json!({"kind": "conflict", "repo": "api", "area": "api:billing"})
    );
    assert_eq!(
        serde_json::to_value(&kinds[3]).unwrap()["payload"],
        serde_json::json!({"pr": "acme/widgets#7", "mergeable": false})
    );
    let seen: Vec<Audience> = kinds.iter().map(EventKind::audience).collect();
    let kept = Audience::MemberAndAdmins;
    assert_eq!(
        seen,
        [kept(ALICE), kept(BOB), kept(BOB), Audience::Everybody]
    );
    assert_eq!(kinds[0].members(), BTreeSet::from([ALICE]));
    assert!(kinds[3].members().is_empty());
    let public = every_kind()
        .into_iter()
        .chain(slot_kinds())
        .chain(review_kinds())
        .chain(worktree_kinds())
        .all(|kind| kind.audience() == Audience::Everybody);
    assert!(
        public,
        "only reports and feedback are kept private; worktree holds are on every member's board"
    );
}

fn worktree_kinds() -> Vec<EventKind> {
    use crate::worktree::{HolderKind, WorktreeName};
    let host = HostName::parse("laptop").unwrap();
    let worktree = WorktreeName::parse("worktree2").unwrap();
    let purpose = Purpose::parse("fix the rounding").unwrap();
    vec![
        EventKind::WorktreeTaken(WorktreeTaken {
            member: ALICE,
            host: host.clone(),
            worktree: worktree.clone(),
            holder: HolderKind::Agent,
            purpose: purpose.clone(),
        }),
        EventKind::WorktreeReleased(WorktreeReleased {
            member: ALICE,
            host: host.clone(),
            worktree: worktree.clone(),
            holder: HolderKind::Session,
            purpose: purpose.clone(),
            cause: WorktreeReleaseCause::Silent,
            by: None,
        }),
        EventKind::WorktreeReleased(WorktreeReleased {
            member: ALICE,
            host,
            worktree,
            holder: HolderKind::Agent,
            purpose,
            cause: WorktreeReleaseCause::Released,
            by: Some(BOB),
        }),
    ]
}

#[test]
fn worktree_events_round_trip_and_carry_the_member_host_worktree_holder_kind_and_purpose_only() {
    let allowed = [
        "member", "host", "worktree", "holder", "purpose", "cause", "by",
    ];
    for kind in worktree_kinds() {
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        assert!(kind.name().starts_with("worktree_"));
        for field in value["payload"].as_object().unwrap().keys() {
            assert!(
                allowed.contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
        assert_eq!(
            (
                kind.message(),
                kind.thread(),
                kind.slot(),
                kind.completion()
            ),
            (None, None, None, None)
        );
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }
    let kinds = worktree_kinds();
    assert_eq!(
        serde_json::to_value(&kinds[0]).unwrap()["payload"],
        serde_json::json!({
            "member": 1,
            "host": "laptop",
            "worktree": "worktree2",
            "holder": "agent",
            "purpose": "fix the rounding",
        })
    );
    assert_eq!(
        serde_json::to_value(&kinds[1]).unwrap()["payload"]["cause"],
        "silent"
    );
    assert_eq!(kinds[1].members(), BTreeSet::from([ALICE]));
    assert_eq!(kinds[2].members(), BTreeSet::from([ALICE, BOB]));
    let bad = r#"{"kind":"worktree_taken","payload":{"member":1,"host":"laptop",
        "worktree":"../x","holder":"agent","purpose":"p"}}"#;
    assert!(serde_json::from_str::<EventKind>(bad).is_err());
}

#[test]
fn a_stale_release_carries_the_item_its_holder_and_when_the_claim_was_last_seen() {
    let last_seen = OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000);
    let kind = EventKind::ReleasedStale(ReleasedStale {
        item: ItemId(4),
        member: BOB,
        last_seen,
    });
    let value = serde_json::to_value(&kind).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "released_stale",
            "payload": {"item": 4, "member": 2, "last_seen": "2024-10-04T00:00:00Z"},
        })
    );
    assert_eq!(kind.name(), "released_stale");
    assert!(parsed_names().iter().any(|name| name == "released_stale"));
    assert_eq!(kind.members(), BTreeSet::from([BOB]));
    assert_eq!(
        (kind.message(), kind.thread(), kind.slot()),
        (None, None, None)
    );
    assert_eq!(kind.audience(), Audience::Everybody);
    assert_eq!(kind.completion(), None, "a release completes nothing");
    let back: EventKind = serde_json::from_value(value).unwrap();
    assert_eq!(back, kind);
}

#[test]
fn areas_given_back_carry_the_item_its_holder_and_the_areas() {
    let kind = EventKind::AreasReturned(AreasReturned {
        item: ItemId(4),
        member: BOB,
        areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
    });
    let value = serde_json::to_value(&kind).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "areas_returned",
            "payload": {"item": 4, "member": 2, "areas": ["api:billing", "web:checkout"]},
        })
    );
    assert_eq!(kind.name(), "areas_returned");
    assert!(parsed_names().iter().any(|name| name == "areas_returned"));
    assert_eq!(kind.members(), BTreeSet::from([BOB]));
    assert_eq!(
        (kind.message(), kind.thread(), kind.slot()),
        (None, None, None)
    );
    assert_eq!(kind.audience(), Audience::Everybody);
    assert_eq!(
        kind.completion(),
        None,
        "giving areas back completes nothing"
    );
    let back: EventKind = serde_json::from_value(value).unwrap();
    assert_eq!(back, kind);
}

#[test]
fn areas_handed_on_carry_the_item_its_holder_the_areas_and_the_state() {
    let kind = EventKind::AreasHandedOn(AreasHandedOn {
        item: ItemId(4),
        member: BOB,
        areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
        state: SourceStatus::parse("Ready for QA").unwrap(),
    });
    let value = serde_json::to_value(&kind).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "areas_handed_on",
            "payload": {"item": 4, "member": 2, "areas": ["api:billing", "web:checkout"],
                        "state": "Ready for QA"},
        })
    );
    assert_eq!(kind.name(), "areas_handed_on");
    assert!(parsed_names().iter().any(|name| name == "areas_handed_on"));
    assert_eq!(kind.members(), BTreeSet::from([BOB]));
    assert_eq!(
        (kind.message(), kind.thread(), kind.slot()),
        (None, None, None)
    );
    assert_eq!(kind.audience(), Audience::Everybody);
    assert_eq!(kind.completion(), None, "handing work on completes nothing");
    let back: EventKind = serde_json::from_value(value).unwrap();
    assert_eq!(back, kind);
}

#[test]
fn a_claim_completes_by_its_holder_by_a_merge_or_by_its_trackers_close_and_nothing_else_does() {
    let completions: Vec<(&str, Option<(ItemId, MemberId)>)> = every_kind()
        .iter()
        .chain(review_kinds().iter())
        .map(|kind| (kind.name(), kind.completion()))
        .filter(|(_, done)| done.is_some())
        .collect();
    assert_eq!(
        completions,
        [
            ("completed", Some((ItemId(4), BOB))),
            ("completed_by_merge", Some((ItemId(4), ALICE))),
            ("completed_by_close", Some((ItemId(4), ALICE))),
        ]
    );
    assert_eq!(
        EventKind::COMPLETION_NAMES,
        ["completed", "completed_by_merge", "completed_by_close"]
    );
}

/// The names the derived parser of [`EventKind`] knows, read from the answer it gives a name
/// it does not know: the parser is generated from the enum, so it lists every variant.
fn parsed_names() -> Vec<String> {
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

#[test]
fn each_kind_answers_to_a_name_the_parser_knows_and_the_parser_knows_each_name_once() {
    let names = parsed_names();
    let distinct: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");
    for kind in every_kind().iter().chain(review_kinds().iter()) {
        assert!(distinct.contains(kind.name()), "{}", kind.name());
    }
}

#[test]
fn every_kind_round_trips_under_its_name() {
    for kind in every_kind() {
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        assert!(value["payload"].is_object(), "{}", kind.name());
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }
}

#[test]
fn values_serialise_in_their_text_forms() {
    let kinds = every_kind();
    let reserved = serde_json::to_value(&kinds[7]).unwrap();
    assert_eq!(
        reserved["payload"],
        serde_json::json!({
            "item": 4,
            "member": 2,
            "areas": ["api:search"],
            "paths": ["api:config/app.yaml"],
        })
    );
    let created = serde_json::to_value(&kinds[0]).unwrap();
    assert_eq!(created["payload"]["external_ref"], "gh:acme/web#12");
}

#[test]
fn item_and_dependency_changes_carry_ids_and_author_only() {
    for kind in every_kind() {
        let allowed: &[&str] = match kind {
            EventKind::ItemUpdated(_) => &["item", "by"],
            EventKind::DependencyAdded(_) | EventKind::DependencyRemoved(_) => {
                &["item", "blocked_by", "by"]
            }
            _ => continue,
        };
        let value = serde_json::to_value(&kind).unwrap();
        let fields: Vec<String> = value["payload"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        for field in &fields {
            assert!(
                allowed.contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
    }
}

#[test]
fn conversation_events_carry_ids_and_author_only() {
    for kind in every_kind() {
        if !matches!(
            kind,
            EventKind::ThreadStarted(_) | EventKind::MessagePosted(_) | EventKind::Acked(_)
        ) {
            continue;
        }
        let value = serde_json::to_value(&kind).unwrap();
        let fields: BTreeSet<String> = value["payload"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        for field in &fields {
            assert!(
                ["thread", "message", "author", "item", "by"].contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
    }
}

fn both_again() -> BTreeSet<MemberId> {
    BTreeSet::from([ALICE, BOB])
}

#[test]
fn wide_claim_events_carry_ids_areas_and_members_only() {
    for kind in every_kind() {
        let allowed: &[&str] = match kind {
            EventKind::WideClaimed(_) => &["item", "member", "areas"],
            EventKind::WideGrantedByAck(_) => &["grant", "item", "area", "by", "to", "decided"],
            _ => continue,
        };
        let value = serde_json::to_value(&kind).unwrap();
        let fields: Vec<String> = value["payload"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(fields.len(), allowed.len(), "{}", kind.name());
        for field in &fields {
            assert!(
                allowed.contains(&field.as_str()),
                "{} carries {field}",
                kind.name()
            );
        }
    }
}

#[test]
fn each_kind_names_its_members_and_its_thread() {
    let named: Vec<(BTreeSet<MemberId>, Option<ThreadId>)> = every_kind()
        .iter()
        .map(|kind| (kind.members(), kind.thread()))
        .collect();
    let messages: Vec<Option<MessageId>> = every_kind().iter().map(EventKind::message).collect();
    let mut expected = vec![None; 26];
    expected[11] = Some(MessageId(6));
    assert_eq!(messages, expected);
    let alice = BTreeSet::from([ALICE]);
    let bob = BTreeSet::from([BOB]);
    let both = BTreeSet::from([ALICE, BOB]);
    assert_eq!(
        named,
        [
            (alice.clone(), None),
            (alice.clone(), None),
            (alice.clone(), None),
            (both.clone(), None),
            (bob.clone(), None),
            (bob.clone(), None),
            (both.clone(), None),
            (bob, None),
            (both.clone(), None),
            (both, None),
            (alice.clone(), Some(ThreadId(5))),
            (alice.clone(), Some(ThreadId(5))),
            (alice.clone(), None),
            (BTreeSet::from([BOB]), None),
            (BTreeSet::from([BOB]), None),
            (alice.clone(), None),
            (BTreeSet::from([BOB]), Some(ThreadId(5))),
            (alice.clone(), None),
            (both_again(), None),
            (BTreeSet::from([BOB]), None),
            (alice, Some(ThreadId(5))),
            (both_again(), None),
            (BTreeSet::new(), None),
            (BTreeSet::new(), None),
            (BTreeSet::new(), Some(ThreadId(8))),
            (BTreeSet::from([ALICE]), None),
        ]
    );
}

#[test]
fn what_yw_wrote_and_the_operators_acts_name_no_member() {
    let started = serde_json::to_value(&every_kind()[24]).unwrap();
    assert_eq!(
        started["payload"],
        serde_json::json!({"thread": 8, "author": null, "item": null})
    );
    let deleted = serde_json::to_value(&every_kind()[23]).unwrap();
    assert_eq!(
        deleted["payload"],
        serde_json::json!({"thread": 5, "by": null})
    );
    let pruned = serde_json::to_value(&every_kind()[22]).unwrap();
    assert_eq!(
        pruned["payload"],
        serde_json::json!({"counts": {"threads": 2, "messages": 5, "events": 40,
                                      "tracker_writes": 0, "forge_statuses": 0,
                                      "proposals": 0}})
    );
    let escalated = serde_json::to_value(&every_kind()[19]).unwrap();
    assert_eq!(
        escalated["payload"],
        serde_json::json!({"subject": {"item": 4}, "by": 2, "by_dibs": false})
    );
    let stored = r#"{"kind":"message_posted","payload":{"thread":1,"message":2,"author":7}}"#;
    let read: EventKind = serde_json::from_str(stored).unwrap();
    assert_eq!(read.members(), BTreeSet::from([MemberId(7)]));
}

#[test]
fn an_escalation_says_whether_yw_raised_it_and_one_stored_before_was_asked_for() {
    let raised = EventKind::Escalated(Escalated {
        subject: EscalationSubject::Item(ItemId(4)),
        by: ALICE,
        by_dibs: true,
    });
    let value = serde_json::to_value(&raised).unwrap();
    assert_eq!(
        value["payload"],
        serde_json::json!({"subject": {"item": 4}, "by": 1, "by_dibs": true})
    );
    assert_eq!(serde_json::from_value::<EventKind>(value).unwrap(), raised);
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "escalated",
        "payload": {"subject": {"item": 4}, "by": 1}
    }))
    .unwrap();
    assert_eq!(
        before,
        EventKind::Escalated(Escalated {
            subject: EscalationSubject::Item(ItemId(4)),
            by: ALICE,
            by_dibs: false,
        })
    );
}

#[test]
fn a_grant_carries_who_decided_and_one_stored_before_was_the_holders() {
    let given = |decided| {
        EventKind::Granted(Granted {
            grant: GrantId(3),
            item: ItemId(4),
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            decided,
            asked_at: None,
        })
    };
    for (decided, name) in [
        (GrantDecision::Holder, "holder"),
        (GrantDecision::InReview, "in_review"),
        (GrantDecision::Waited, "waited"),
    ] {
        let value = serde_json::to_value(given(decided)).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                               "from": 1, "to": 2, "decided": name})
        );
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, given(decided));
    }
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "granted",
        "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2}
    }))
    .unwrap();
    assert_eq!(before, given(GrantDecision::Holder));
}

#[test]
fn a_grant_carries_when_its_request_was_asked_and_one_stored_without_it_was_asked_never() {
    let asked_at =
        OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000) + time::Duration::seconds(90);
    let answered = EventKind::Granted(Granted {
        grant: GrantId(3),
        item: ItemId(4),
        area: area("api:billing"),
        from: ALICE,
        to: BOB,
        decided: GrantDecision::Waited,
        asked_at: Some(asked_at),
    });
    let value = serde_json::to_value(&answered).unwrap();
    assert_eq!(
        value["payload"],
        serde_json::json!({"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                           "decided": "waited", "asked_at": "2024-10-04T00:01:30Z"})
    );
    assert_eq!(
        serde_json::from_value::<EventKind>(value).unwrap(),
        answered
    );
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "granted",
        "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                    "decided": "waited"}
    }))
    .unwrap();
    let EventKind::Granted(before) = before else {
        panic!("{before:?}");
    };
    assert_eq!(before.asked_at, None);
}

#[test]
fn a_collisions_order_carries_its_kind_items_the_item_first_the_rule_and_whether_it_changed() {
    let items = BTreeSet::from([ItemId(4), ItemId(5)]);
    let ordered = |order, changed| {
        EventKind::OverlapOrdered(OverlapOrdered {
            kind: OverlapKind::Contract,
            items: items.clone(),
            order,
            changed,
        })
    };
    let decided = ordered(
        OverlapOrder::First {
            item: ItemId(5),
            because: OrderRule::Priority,
        },
        true,
    );
    let tied = ordered(OverlapOrder::Tied, false);
    for (kind, payload) in [
        (
            &decided,
            serde_json::json!({"kind": "contract", "items": [4, 5], "first": 5,
                               "rule": "priority", "changed": true}),
        ),
        (
            &tied,
            serde_json::json!({"kind": "contract", "items": [4, 5], "first": null,
                               "rule": "tied", "changed": false}),
        ),
    ] {
        let value = serde_json::to_value(kind).unwrap();
        assert_eq!(value["kind"], "overlap_ordered");
        assert_eq!(kind.name(), "overlap_ordered");
        assert_eq!(value["payload"], payload);
        assert_eq!(&serde_json::from_value::<EventKind>(value).unwrap(), kind);
        assert!(
            kind.members().is_empty(),
            "an order names items, not members"
        );
        assert_eq!(
            (
                kind.message(),
                kind.thread(),
                kind.slot(),
                kind.completion(),
                kind.audience()
            ),
            (None, None, None, None, Audience::Everybody)
        );
    }
    let refused = serde_json::json!({
        "kind": "overlap_ordered",
        "payload": {"kind": "same_file", "items": [4, 5], "first": 4, "rule": "tied",
                    "changed": false}
    });
    assert!(serde_json::from_value::<EventKind>(refused).is_err());
}

#[test]
fn an_order_is_recorded_for_an_overlap_that_carries_one_and_for_no_other() {
    let paths = BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]);
    let items = BTreeSet::from([ItemId(4), ItemId(5)]);
    let unordered =
        Overlap::new(OverlapKind::SameFile, items.clone(), None, paths.clone()).unwrap();
    assert_eq!(OverlapOrdered::of(&unordered, false), None);
    let order = OverlapOrder::First {
        item: ItemId(4),
        because: OrderRule::Older,
    };
    let ordered = unordered.with_order(Some(order)).unwrap();
    assert_eq!(
        OverlapOrdered::of(&ordered, true),
        Some(OverlapOrdered {
            kind: OverlapKind::SameFile,
            items,
            order,
            changed: true,
        })
    );
}

#[test]
fn a_wide_grant_by_ack_carries_who_acknowledged_and_one_stored_before_was_the_holders() {
    let given = |decided| {
        EventKind::WideGrantedByAck(WideGrantedByAck {
            grant: GrantId(3),
            item: ItemId(4),
            area: area("api:billing"),
            by: ALICE,
            to: BOB,
            decided,
        })
    };
    for (decided, name) in [
        (GrantDecision::Holder, "holder"),
        (GrantDecision::Untouched, "untouched"),
        (GrantDecision::Waited, "waited"),
    ] {
        let value = serde_json::to_value(given(decided)).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                               "by": 1, "to": 2, "decided": name})
        );
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, given(decided));
    }
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "wide_granted_by_ack",
        "payload": {"grant": 3, "item": 4, "area": "api:billing", "by": 1, "to": 2}
    }))
    .unwrap();
    assert_eq!(before, given(GrantDecision::Holder));
}

#[test]
fn a_revoke_names_who_revoked_and_one_stored_before_names_nobody() {
    let ended = |cause, by| {
        EventKind::GrantRevoked(GrantRevoked {
            grant: GrantId(3),
            item: ItemId(4),
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            cause,
            by,
        })
    };
    let revoked = ended(GrantEnd::Revoked, Some(MemberId(9)));
    let value = serde_json::to_value(&revoked).unwrap();
    assert_eq!(
        value["payload"],
        serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                           "from": 1, "to": 2, "cause": "revoked", "by": 9})
    );
    assert_eq!(serde_json::from_value::<EventKind>(value).unwrap(), revoked);
    assert_eq!(revoked.members(), BTreeSet::from([ALICE, BOB, MemberId(9)]));
    let before: EventKind = serde_json::from_value(serde_json::json!({
        "kind": "grant_revoked",
        "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                    "cause": "revoked"}
    }))
    .unwrap();
    assert_eq!(before, ended(GrantEnd::Revoked, None));
    assert_eq!(
        ended(GrantEnd::GrantorLeft, None).members(),
        BTreeSet::from([ALICE, BOB])
    );
}

#[test]
fn an_invalid_value_in_a_payload_is_refused_on_reading() {
    let text = r#"{"kind":"released","payload":{"item":1,"member":2}}"#;
    assert!(serde_json::from_str::<EventKind>(text).is_ok());
    let bad_area =
        r#"{"kind":"reserved","payload":{"item":1,"member":2,"areas":["Api:x"],"paths":[]}}"#;
    assert!(serde_json::from_str::<EventKind>(bad_area).is_err());
}
