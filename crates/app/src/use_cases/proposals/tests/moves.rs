//! What the project's log tells of proposals.

use yw_domain::event::EventKind;
use yw_domain::proposal::ProposalPlace;

use super::*;

/// Where the log tells that a proposal went since the last look, and by whose doing.
async fn told_since(env: &Env, seen: &mut usize) -> Vec<(MemberId, ProposalPlace)> {
    let kinds = env.kinds_after(*seen).await;
    *seen += kinds.len();
    let moved = kinds.into_iter().filter_map(|kind| {
        if let EventKind::CandidateMoved(moved) = kind {
            Some((moved.by, moved.to))
        } else {
            None
        }
    });
    moved.collect()
}

#[tokio::test]
async fn the_log_tells_each_place_that_a_proposal_comes_to_once_and_nothing_between() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let leads = process("one");
    let hand = &leads.hand;
    let mut seen = env.events().await.len();

    let id = proposed(&env, bob, candidate('1')).await.id;
    let told = told_since(&env, &mut seen).await;
    assert_eq!(told, [(bob.member, ProposalPlace::Waiting)]);
    proposals.propose(bob, candidate('1')).await.unwrap();
    assert_eq!(told_since(&env, &mut seen).await, []);
    proposals.approve(alice, id).await.unwrap();
    let told = told_since(&env, &mut seen).await;
    assert_eq!(told, [(alice.member, ProposalPlace::Approved)]);
    proposals.approve(alice, id).await.unwrap();
    proposals.begin(bob, id, &leads, host()).await.unwrap();
    proposals.sign(bob, id, hand).await.unwrap();
    proposals.let_go(bob, id, hand).await.unwrap();
    proposals.begin(bob, id, &leads, host()).await.unwrap();
    assert_eq!(told_since(&env, &mut seen).await, []);

    let taken = || PublicationFact::Taken {
        reference: called("run 7"),
    };
    let refused = PublicationFact::Refused {
        why: words("No such branch"),
    };
    let begun = PublicationFact::Begun {
        why: words("The tag is there"),
    };
    for (fact, to) in [
        (refused, Some(ProposalPlace::Approved)),
        (begun, None),
        (taken(), Some(ProposalPlace::Taken)),
        (taken(), None),
        (live("2.0.0"), Some(ProposalPlace::Published)),
        (live("2.0.0"), None),
    ] {
        if matches!(
            fact,
            PublicationFact::Refused { .. } | PublicationFact::Begun { .. }
        ) {
            proposals.ask(bob, id, &leads).await.unwrap();
            let told = told_since(&env, &mut seen).await;
            assert_eq!(told, [(bob.member, ProposalPlace::Publishing)]);
        }
        proposals.record(bob, id, hand, fact).await.unwrap();
        let told = told_since(&env, &mut seen).await;
        let expected: Vec<_> = to.into_iter().map(|to| (bob.member, to)).collect();
        assert_eq!(told, expected);
    }
}

#[tokio::test]
async fn the_log_tells_that_a_proposal_closed_and_that_another_approval_took_the_place_of_one() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let carol = env.signed_in("carol", Role::Member).await;
    let proposals = Proposals::new(&env.deps);
    let declined = proposed(&env, bob, candidate('1')).await.id;
    let withdrawn = proposed(&env, bob, candidate('2')).await.id;
    let lapsed = approved(&env, candidate('3')).await;
    applies(&env, ONE_APPROVER).await;
    let mut seen = env.events().await.len();
    let why = words("Not on a Friday");
    proposals.decline(&carol, declined, why).await.unwrap();
    proposals
        .withdraw(bob, withdrawn, taking_back(None))
        .await
        .unwrap();
    proposals.approve(&carol, lapsed).await.unwrap();
    let why = words("It did not start");
    publishes(&env, lapsed, PublicationFact::Failed { why }).await;
    let told = told_since(&env, &mut seen).await;
    assert_eq!(
        told,
        [
            (carol.member, ProposalPlace::Declined),
            (bob.member, ProposalPlace::Withdrawn),
            (carol.member, ProposalPlace::Approved),
            (bob.member, ProposalPlace::Publishing),
            (bob.member, ProposalPlace::Failed),
        ]
    );
}
