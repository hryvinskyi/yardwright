//! What the pages are told of the proposals.

use yw_domain::proposal::{CandidateDigest, Choices, TakingBack};

use super::*;

/// Nothing goes to `production` with these.
const ELSEWHERE: &str = r#"{"recipients": [{"name": "staging", "approvers": ["alice"]}]}"#;

/// The numbers that wait for the approval of `viewer`.
async fn waiting(env: &Env, viewer: &Actor) -> Vec<ProposalId> {
    let glance = Proposals::new(&env.deps).glance(viewer).await.unwrap();
    glance.waiting.into_iter().map(|one| one.id).collect()
}

#[tokio::test]
async fn whoever_may_approve_is_told_which_candidates_wait_for_them_and_nobody_else() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let carol = env.signed_in("carol", Role::Member).await;
    let proposals = Proposals::new(&env.deps);
    assert!(!proposals.glance(bob).await.unwrap().has_any);

    let first = proposed(&env, bob, candidate('1')).await.id;
    let second = proposed(&env, alice, candidate('2')).await.id;
    assert_eq!(waiting(&env, alice).await, [first, second]);
    assert_eq!(waiting(&env, bob).await, [], "an admin approves");
    assert!(proposals.glance(bob).await.unwrap().has_any);

    proposals.approve(alice, first).await.unwrap();
    assert_eq!(waiting(&env, alice).await, [second]);
    applies(&env, ONE_APPROVER).await;
    let theirs = waiting(&env, &carol).await;
    assert_eq!(theirs, [first, second], "the approval of alice lapsed");
    assert_eq!(waiting(&env, alice).await, []);

    let second_person = r#"{"recipients": [
        {"name": "production", "approvers": ["alice", "carol"], "second_person": true}
    ]}"#;
    applies(&env, second_person).await;
    assert_eq!(waiting(&env, alice).await, [], "alice proposed the second");
    applies(&env, ELSEWHERE).await;
    assert_eq!(
        waiting(&env, alice).await,
        [],
        "nothing goes there any more"
    );

    for id in [first, second] {
        proposals
            .withdraw(alice, id, taking_back(None))
            .await
            .unwrap();
    }
    assert!(
        proposals.glance(bob).await.unwrap().has_any,
        "they are kept"
    );
}

#[tokio::test]
async fn proposals_stand_in_the_order_in_which_they_matter_to_whoever_looks() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let mut ids = Vec::new();
    for digit in ['1', '2', '3', '4', '5', '6'] {
        ids.push(proposed(&env, bob, candidate(digit)).await.id);
    }
    proposals.approve(alice, ids[4]).await.unwrap();
    for closed in [ids[1], ids[0], ids[5]] {
        env.advance(Duration::minutes(1));
        proposals
            .withdraw(bob, closed, taking_back(None))
            .await
            .unwrap();
    }

    let number = |one: &NamedProposal| one.proposal.id;
    let seen = proposals.overview(alice, 2).await.unwrap();
    let open: Vec<_> = seen.open.iter().map(|one| number(&one.named)).collect();
    assert_eq!(open, [ids[3], ids[2], ids[4]]);
    let waits: Vec<_> = seen.open.iter().map(|one| one.waits_for_viewer).collect();
    assert_eq!(waits, [true, true, false]);
    let stands: Vec<_> = seen
        .open
        .iter()
        .map(|one| one.is_approval_standing)
        .collect();
    assert_eq!(stands, [false, false, true]);
    let closed: Vec<_> = seen.closed.iter().map(number).collect();
    assert_eq!((closed, seen.has_more_closed), (vec![ids[5], ids[0]], true));

    let seen = proposals.overview(bob, 3).await.unwrap();
    let open: Vec<_> = seen.open.iter().map(|one| number(&one.named)).collect();
    assert_eq!(open, [ids[4], ids[3], ids[2]], "none waits for bob");
    assert_eq!((seen.closed.len(), seen.has_more_closed), (3, false));
}

#[tokio::test]
async fn a_proposal_that_another_publication_overtook_waits_for_nobody() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let overtaken = proposed(&env, bob, candidate('1')).await.id;
    let begun = approved(&env, candidate('2')).await;
    env.advance(Duration::minutes(1));
    publishes(&env, begun, live("1.4.0")).await;
    let later = proposed(&env, bob, candidate('3')).await.id;

    assert_eq!(waiting(&env, alice).await, [later]);
    let seen = proposals.overview(alice, 0).await.unwrap().open;
    let seen: Vec<_> = seen
        .iter()
        .map(|one| {
            let id = one.named.proposal.id;
            (id, one.is_overtaken, one.waits_for_viewer)
        })
        .collect();
    assert_eq!(seen, [(later, false, true), (overtaken, true, false)]);
    let listed = proposals.list(bob, ProposalsListed::All).await.unwrap();
    let listed: Vec<_> = listed
        .iter()
        .map(|one| (one.named.proposal.id, one.overtaken_at))
        .collect();
    let since = Some(env.deps.clock.now());
    assert_eq!(listed, [(later, None), (begun, None), (overtaken, since)]);

    let shown = proposals.show(alice, overtaken).await.unwrap();
    let version = shown.overtaken_by.and_then(|last| last.version);
    assert_eq!(version, Some(called("1.4.0")));
    let decides = Choices {
        approve: false,
        decline: true,
        publish: false,
        take_back: TakingBack::Withdraw,
    };
    assert_eq!(shown.choices, decides);
    let approval = proposals.approve(alice, overtaken).await;
    assert_eq!(refused(approval).0, "recipient_moved");
}

#[tokio::test]
async fn what_waits_for_whoever_looks_is_listed_however_many_are_newer() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let first = proposed(&env, bob, candidate('1')).await.id;
    for number in 0..MOST_PROPOSALS_LISTED {
        let digest = CandidateDigest::parse(&format!("{number:064x}")).unwrap();
        let one = ProposedCandidate {
            candidate: digest,
            ..candidate('2')
        };
        approved(&env, one).await;
    }
    let seen = proposals.overview(alice, 0).await.unwrap();
    assert_eq!(seen.open.len(), 200);
    assert_eq!(seen.open[0].named.proposal.id, first);
    assert!(seen.has_more_open);
}

#[tokio::test]
async fn a_proposal_is_shown_by_its_number_with_what_the_viewer_may_decide() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let first = proposed(&env, bob, candidate('1')).await.id;
    proposals
        .withdraw(bob, first, taking_back(None))
        .await
        .unwrap();
    let again = proposed(&env, bob, candidate('1')).await.id;

    let closed = proposals.show(alice, first).await.unwrap();
    assert_eq!(closed.named.proposal.id, first);
    assert_eq!(closed.choices.take_back, TakingBack::No);
    let withdraw = Choices {
        approve: false,
        decline: false,
        publish: false,
        take_back: TakingBack::Withdraw,
    };
    let bobs = proposals.show(bob, again).await.unwrap().choices;
    assert_eq!(bobs, withdraw);
    let decides = Choices {
        approve: true,
        decline: true,
        ..withdraw
    };
    let alices = proposals.show(alice, again).await.unwrap().choices;
    assert_eq!(alices, decides);
    applies(&env, ELSEWHERE).await;
    let alices = proposals.show(alice, again).await.unwrap().choices;
    let closes = Choices {
        approve: false,
        ..decides
    };
    assert_eq!(alices, closes, "an admin closes what goes nowhere any more");
    let missing = proposals.show(alice, ProposalId(9999)).await;
    assert_eq!(refused(missing).0, "not_found");
}
