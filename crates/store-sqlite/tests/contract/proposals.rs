//! The contract of the candidates put before those who may approve them: each is kept whole however far it
//! came, a candidate is proposed once at a time and a recipient has one publication under way, and of
//! those that closed long ago the last that went out to a recipient and the last that failed there stay.

use super::*;

use yw_app::ports::{OpenProposal, ProposalsListed, PublicationEnd};
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{
    Approval, ApprovalSought, ByHand, ByHandFile, CandidateDigest, CandidateStart, Closing, Hand,
    HandHeld, HowLeft, LeftBase, LeftOut, Proposal, ProposalEnd, ProposalState, ProposalWords,
    ProposedBase, ProposedCandidate, ProposedChange, ProposedCheck, ProposedName, ProposedSetting,
    PublicationFault, WayDigest, WayToPublish, WhatItIsCalled,
};
use yw_domain::recipient::RecipientName;
use yw_domain::run::foreign_line::ForeignLine;

contract!(
    a_proposal_is_kept_whole_however_far_it_came,
    a_candidate_is_proposed_once_at_a_time,
    one_publication_at_a_time_may_have_done_something_at_a_recipient,
    proposals_are_found_by_what_is_asked_of_them,
    an_open_proposal_is_listed_however_many_closed_after_it_and_told_of_in_brief,
    a_candidate_is_found_by_its_beginning_with_its_open_proposal_or_the_newest,
    the_last_end_at_a_recipient_is_told_as_of_a_moment,
    of_the_proposals_closed_long_ago_the_last_that_went_out_and_the_last_that_failed_stay,
    a_proposal_naming_a_missing_member_fails_the_commit,
);

fn words(text: &str) -> ProposalWords {
    ProposalWords::parse(text).unwrap()
}

fn called(text: &str) -> WhatItIsCalled {
    WhatItIsCalled::parse(text).unwrap()
}

fn recipient(name: &str) -> RecipientName {
    RecipientName::parse(name).unwrap()
}

fn digest(digit: char) -> CandidateDigest {
    CandidateDigest::parse(&digit.to_string().repeat(64)).unwrap()
}

/// The candidate whose digest is made of `digit`, for `to`.
fn candidate(digit: char, to: &str) -> ProposedCandidate {
    let name = |text| ProposedName::parse(text).unwrap();
    let commit = |digit: char| CommitSha::parse_full(&digit.to_string().repeat(40)).unwrap();
    ProposedCandidate {
        candidate: digest(digit),
        name: name("release"),
        recipient: recipient(to),
        base: ProposedBase {
            name: name("main"),
            commit: commit('a'),
        },
        commit: commit('b'),
        changes: vec![ProposedChange {
            name: name("12"),
            revision: commit('c'),
            title: ForeignLine::of("Tax rates"),
            item: Some(ExternalRef::parse("gh:acme/widgets#42").unwrap()),
            adds: 2,
        }],
        check: ProposedCheck {
            by: vec![name("tests")],
            at: at(5),
            host: HostName::parse("alice-mac").unwrap(),
        },
        way: WayToPublish {
            program: name("deploy"),
            version: name("1.0.0"),
            settings: [(name("service"), ProposedSetting::parse("\"shop\"").unwrap())].into(),
            variables: vec![name("SHOP_TOKEN")],
            digest: WayDigest::parse(&"d".repeat(64)).unwrap(),
        },
        way_back: Some(words("deploy the version before it")),
        by_hand: vec![ByHand {
            what: words("restore the backup"),
            files: vec![ByHandFile {
                path: RelPath::parse("migrations/7.sql").unwrap(),
                change: name("12"),
            }],
            more: 1,
        }],
        leaves_out: Some(LeftOut {
            since: digest('0'),
            base: Some(LeftBase {
                name: name("main"),
                commit: commit('9'),
                how: HowLeft::Unclear,
            }),
            changes: Vec::new(),
        }),
    }
}

/// A proposal of alice's that waits.
fn waits(id: u64, digit: char, to: &str) -> Proposal {
    Proposal::new(ProposalId(id), candidate(digit, to), ALICE, at(10)).unwrap()
}

fn approval() -> Approval {
    Approval {
        by: BOB,
        at: at(20),
    }
}

/// It may have done something outside.
fn publishes(proposal: Proposal) -> Proposal {
    let state = ProposalState::Publishing {
        approval: approval(),
        asked_until: Some(at(400)),
        begun: Some(words("the tag is there")),
        taken: Some(called("run 12")),
    };
    Proposal { state, ..proposal }
}

fn closes(proposal: Proposal, end: ProposalEnd, seconds: i64) -> Proposal {
    let state = ProposalState::Closed(Closing {
        by: BOB,
        at: at(seconds),
        approval: Some(approval()),
        taken: Some(called("run 12")),
        end,
    });
    Proposal { state, ..proposal }
}

fn published() -> ProposalEnd {
    ProposalEnd::Published {
        version: called("1.4.0"),
        names_commit: true,
    }
}

fn failed() -> ProposalEnd {
    let why = words("the health check failed");
    ProposalEnd::Failed {
        fault: PublicationFault::Told { why },
    }
}

fn led(proposal: Proposal, by: MemberId) -> Proposal {
    let hand = Some(HandHeld {
        hand: Hand::parse("process-1").unwrap(),
        by,
        host: HostName::parse("alice-mac").unwrap(),
        since: at(30),
        seen_at: at(40),
    });
    Proposal { hand, ..proposal }
}

async fn keep(store: &Arc<dyn Store>, project: ProjectId, proposals: &[Proposal]) {
    let mut tx = store.begin().await.unwrap();
    for proposal in proposals {
        tx.insert_proposal(project, proposal).await.unwrap();
    }
    tx.commit().await.unwrap();
}

fn numbers(proposals: &[Proposal]) -> Vec<u64> {
    proposals.iter().map(|one| one.id.get()).collect()
}

async fn a_proposal_is_kept_whole_however_far_it_came(store: Arc<dyn Store>) {
    seed(&store).await;
    let told = Proposal {
        thread: Some(ThreadId(7)),
        ..waits(1, '1', "production")
    };
    keep(&store, A, std::slice::from_ref(&told)).await;
    let elsewhere = Proposal {
        by: DAVE,
        ..waits(1, '2', "production")
    };
    keep(&store, B, std::slice::from_ref(&elsewhere)).await;

    let approved = |refused| ProposalState::Approved {
        approval: approval(),
        refused,
    };
    let found_outside = ProposalState::Publishing {
        approval: approval(),
        asked_until: None,
        begun: None,
        taken: None,
    };
    let declined = ProposalState::Closed(Closing {
        by: BOB,
        at: at(50),
        approval: None,
        taken: None,
        end: ProposalEnd::Declined {
            why: words("not on Friday"),
        },
    });
    let withdrawn = ProposalEnd::Withdrawn { why: None };
    let with = |state| Proposal {
        state,
        ..told.clone()
    };
    let stages = [
        with(approved(None)),
        led(with(approved(Some(words("the window is closed")))), ALICE),
        with(found_outside),
        led(publishes(told.clone()), BOB),
        with(declined),
        closes(told.clone(), withdrawn, 50),
        closes(told.clone(), published(), 50),
        led(closes(told.clone(), failed(), 50), ALICE),
    ];
    for stage in stages {
        let mut tx = store.begin().await.unwrap();
        tx.update_proposal(A, &stage).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.read().await.unwrap();
        let kept = tx.proposal(A, ProposalId(1)).await.unwrap();
        assert_eq!(kept.as_ref(), Some(&stage));
        let other = tx.proposal(B, ProposalId(1)).await.unwrap();
        assert_eq!(other.as_ref(), Some(&elsewhere));
        assert_eq!(tx.proposal(A, ProposalId(2)).await.unwrap(), None);
    }
}

async fn a_candidate_is_proposed_once_at_a_time(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = waits(1, '1', "production");
    keep(&store, A, std::slice::from_ref(&first)).await;
    let again = waits(2, '1', "production");
    let mut tx = store.begin().await.unwrap();
    assert!(is_duplicate(tx.insert_proposal(A, &again).await));
    drop(tx);

    let mut tx = store.begin().await.unwrap();
    let withdrawn = closes(first, ProposalEnd::Withdrawn { why: None }, 50);
    tx.update_proposal(A, &withdrawn).await.unwrap();
    tx.insert_proposal(A, &again).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    let open = tx.open_proposal_of(A, &digest('1')).await.unwrap();
    assert_eq!(open, Some(again));
}

async fn one_publication_at_a_time_may_have_done_something_at_a_recipient(store: Arc<dyn Store>) {
    seed(&store).await;
    let one = publishes(waits(1, '1', "production"));
    let second = waits(2, '2', "production");
    let elsewhere = waits(3, '3', "staging");
    keep(&store, A, &[one, second.clone(), elsewhere.clone()]).await;

    let mut tx = store.begin().await.unwrap();
    let elsewhere = publishes(elsewhere);
    tx.update_proposal(A, &elsewhere).await.unwrap();
    let refused = tx.update_proposal(A, &publishes(second)).await;
    assert!(is_duplicate(refused));
}

async fn proposals_are_found_by_what_is_asked_of_them(store: Arc<dyn Store>) {
    seed(&store).await;
    let proposals = [
        led(waits(1, '1', "production"), ALICE),
        led(closes(waits(2, '2', "production"), published(), 50), ALICE),
        led(waits(3, '3', "production"), BOB),
        waits(4, '4', "staging"),
    ];
    keep(&store, A, &proposals).await;
    let daves = Proposal {
        by: DAVE,
        ..waits(9, '1', "production")
    };
    keep(&store, B, &[daves]).await;

    let mut tx = store.read().await.unwrap();
    let to = tx.open_proposals_to(A, &recipient("production")).await;
    assert_eq!(numbers(&to.unwrap()), [1, 3]);
    let led_by = tx.open_proposals_led_by(A, ALICE).await;
    assert_eq!(numbers(&led_by.unwrap()), [1]);
    let of = tx.open_proposal_of(A, &digest('2')).await.unwrap();
    assert_eq!(of, None, "it closed");
    for (listed, most, expected) in [
        (ProposalsListed::All, 9, vec![4, 3, 2, 1]),
        (ProposalsListed::Open, 9, vec![4, 3, 1]),
        (ProposalsListed::Open, 2, vec![4, 3]),
    ] {
        let found = tx.proposals(A, listed, most).await.unwrap();
        assert_eq!(numbers(&found), expected, "{listed:?}, {most} at most");
    }
}

async fn an_open_proposal_is_listed_however_many_closed_after_it_and_told_of_in_brief(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let approved = Proposal {
        state: ProposalState::Approved {
            approval: approval(),
            refused: None,
        },
        ..waits(3, '3', "staging")
    };
    let taken_back = |id, digit, seconds| {
        let end = ProposalEnd::Withdrawn { why: None };
        closes(waits(id, digit, "production"), end, seconds)
    };
    let proposals = [
        waits(1, '1', "production"),
        taken_back(2, '2', 90),
        approved,
        taken_back(4, '4', 70),
        taken_back(5, '5', 80),
        publishes(waits(6, '6', "production")),
    ];
    let mut tx = store.read().await.unwrap();
    assert!(!tx.has_proposals(A).await.unwrap());
    drop(tx);
    keep(&store, A, &proposals).await;

    let mut tx = store.read().await.unwrap();
    for (listed, expected) in [
        (ProposalsListed::Open, vec![6, 3]),
        (ProposalsListed::Closed, vec![2, 5]),
    ] {
        let found = tx.proposals(A, listed, 2).await.unwrap();
        assert_eq!(numbers(&found), expected, "{listed:?}");
    }
    let brief = |id, digit, to, approval, has_begun| OpenProposal {
        id: ProposalId(id),
        candidate: digest(digit),
        recipient: recipient(to),
        sought: ApprovalSought {
            by: ALICE,
            at: at(10),
            approval,
            has_begun,
        },
    };
    assert_eq!(
        tx.open_proposals_in_brief(A).await.unwrap(),
        [
            brief(1, '1', "production", None, false),
            brief(3, '3', "staging", Some(approval()), false),
            brief(6, '6', "production", Some(approval()), true),
        ]
    );
    assert!(tx.has_proposals(A).await.unwrap());
    assert_eq!(tx.open_proposals_in_brief(B).await.unwrap(), []);
    assert!(!tx.has_proposals(B).await.unwrap());
}

async fn a_candidate_is_found_by_its_beginning_with_its_open_proposal_or_the_newest(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let taken_back = || ProposalEnd::Withdrawn { why: None };
    let mut similar = waits(6, '1', "staging");
    let digest_of_similar = format!("11{}", "2".repeat(62));
    similar.proposed.candidate = CandidateDigest::parse(&digest_of_similar).unwrap();
    let proposals = [
        closes(waits(1, '1', "production"), taken_back(), 50),
        // Numbers need not grow with time.
        waits(2, '1', "production"),
        closes(waits(3, '1', "production"), failed(), 60),
        closes(waits(4, '2', "shop"), taken_back(), 70),
        closes(waits(5, '2', "shop"), taken_back(), 40),
        similar.clone(),
    ];
    keep(&store, A, &proposals).await;

    let mut tx = store.read().await.unwrap();
    let similar = similar.proposed.candidate;
    for (start, most, expected) in [
        ("1", 9, vec![digest('1'), similar.clone()]),
        ("1", 1, vec![digest('1')]),
        ("112", 9, vec![similar]),
        ("2222", 9, vec![digest('2')]),
        ("21", 9, vec![]),
    ] {
        let start = CandidateStart::parse(start).unwrap();
        let found = tx.candidates_starting_with(A, &start, most).await.unwrap();
        assert_eq!(found, expected, "{start}, {most} at most");
    }
    for (candidate, expected) in [('1', Some(2)), ('2', Some(5)), ('3', None)] {
        let latest = tx.latest_proposal_of(A, &digest(candidate)).await.unwrap();
        assert_eq!(latest.map(|one| one.id.get()), expected, "{candidate}");
    }
    let in_use = tx.recipients_in_use(A).await.unwrap();
    assert_eq!(in_use, [recipient("production"), recipient("staging")]);
}

async fn the_last_end_at_a_recipient_is_told_as_of_a_moment(store: Arc<dyn Store>) {
    seed(&store).await;
    let to = |id, digit, name: &str, end, seconds| closes(waits(id, digit, name), end, seconds);
    let withdrawn = ProposalEnd::Withdrawn { why: None };
    // The one that was proposed last did not come out last.
    let proposals = [
        to(1, '1', "production", published(), 90),
        to(2, '2', "production", published(), 60),
        to(3, '3', "production", failed(), 70),
        to(4, '4', "staging", published(), 80),
        to(5, '5', "production", withdrawn, 95),
    ];
    keep(&store, A, &proposals).await;

    let mut tx = store.read().await.unwrap();
    let there = recipient("production");
    for (end, before, expected) in [
        (PublicationEnd::Published, None, Some(1)),
        (PublicationEnd::Published, Some(at(90)), Some(2)),
        (PublicationEnd::Published, Some(at(60)), None),
        (PublicationEnd::Failed, None, Some(3)),
    ] {
        let last = tx.last_ended_at(A, &there, end, before).await.unwrap();
        let last = last.map(|one| one.id.get());
        assert_eq!(last, expected, "{end:?} before {before:?}");
    }
    let among = ['1', '3', '4', '5', '9'].map(digest).into();
    let of = tx.published_among(A, &among).await.unwrap();
    assert_eq!(of, [digest('1'), digest('4')]);
    assert_eq!(tx.published_among(B, &among).await.unwrap(), []);
    let last = [(there, at(90)), (recipient("staging"), at(80))];
    assert_eq!(tx.last_ends(A).await.unwrap(), last.into());
    assert!(tx.last_ends(B).await.unwrap().is_empty());
}

async fn of_the_proposals_closed_long_ago_the_last_that_went_out_and_the_last_that_failed_stay(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let proposals = [
        closes(waits(1, '1', "production"), published(), 60),
        closes(waits(2, '2', "production"), published(), 50),
        closes(waits(3, '3', "production"), failed(), 70),
        closes(waits(4, '4', "staging"), published(), 40),
        closes(waits(5, '5', "staging"), failed(), 100),
        waits(6, '6', "staging"),
        closes(waits(7, '7', "production"), failed(), 55),
    ];
    keep(&store, A, &proposals).await;
    let daves = Proposal {
        by: DAVE,
        ..waits(2, '2', "production")
    };
    let state = ProposalState::Closed(Closing {
        by: DAVE,
        at: at(50),
        approval: None,
        taken: None,
        end: failed(),
    });
    keep(&store, B, &[Proposal { state, ..daves }]).await;

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.delete_old_proposals(A, at(100)).await.unwrap(), 2);
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    let left = tx.proposals(A, ProposalsListed::All, 9).await.unwrap();
    assert_eq!(numbers(&left), [6, 5, 4, 3, 1]);
    let theirs = tx.proposals(B, ProposalsListed::All, 9).await.unwrap();
    assert_eq!(numbers(&theirs), [2]);
}

async fn a_proposal_naming_a_missing_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let whole = led(closes(waits(1, '1', "production"), published(), 50), ALICE);
    let mut unknown_closer = whole.clone();
    let mut unknown_approver = whole.clone();
    if let ProposalState::Closed(closing) = &mut unknown_closer.state {
        closing.by = DAVE;
    }
    if let ProposalState::Closed(closing) = &mut unknown_approver.state {
        closing.approval = Some(Approval {
            by: DAVE,
            at: at(20),
        });
    }
    let unknown_proposer = Proposal {
        by: DAVE,
        ..whole.clone()
    };
    for proposal in [
        unknown_proposer,
        unknown_approver,
        unknown_closer,
        led(whole, DAVE),
    ] {
        let mut tx = store.begin().await.unwrap();
        tx.insert_proposal(A, &proposal).await.unwrap();
        assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
    }
}
